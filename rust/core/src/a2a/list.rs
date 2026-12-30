//! Stable pagination over one caller's task snapshots.
use super::{
    fault::Fault,
    handler::{Incoming, limited},
    messages::{field, text},
    tasks::{Task, TaskState},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

/// A scoped query. Defaults to the latest 50 tasks, all history and no artifacts.
#[derive(Clone)]
#[non_exhaustive]
pub struct ListTasksRequest {
    /// Restrict to one conversation. Empty matches all.
    pub context_id: String,
    /// Optional exact state filter.
    pub status: Option<TaskState>,
    /// Maximum page size, from one to 100.
    pub page_size: u32,
    /// Cursor issued by the previous page, empty on the first page.
    pub page_token: String,
    /// Optional strict lower bound on the timestamp in UTC milliseconds.
    pub after_ms: Option<i64>,
    /// Include artifacts in the protocol response.
    pub include_artifacts: bool,
    /// Most recent messages to include. Absent means the full history.
    pub history_length: Option<u32>,
}
impl Default for ListTasksRequest {
    fn default() -> Self {
        Self {
            context_id: String::new(),
            status: None,
            page_size: 50,
            page_token: String::new(),
            after_ms: None,
            include_artifacts: false,
            history_length: None,
        }
    }
}

/// One visible page, with its count before applying the cursor.
pub struct TaskPage {
    /// Tasks ordered newest first.
    pub tasks: Vec<Task>,
    /// Empty on the last page.
    pub next_page_token: String,
    /// Total count after filtering and before pagination.
    pub total_size: usize,
}

fn stamp(task: &Task) -> &str {
    task.history.as_ref().map_or("", |history| &history.timestamp)
}

fn cursor(task: &Task) -> String {
    STANDARD.encode(format!("{}|{}", stamp(task), task.id))
}

impl ListTasksRequest {
    pub(super) fn parse(params: &Value) -> Result<Self, Fault> {
        let size = match params.get("pageSize") {
            None | Some(Value::Null) => Self::default().page_size,
            Some(value) => value.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default(),
        };
        if !(1..=100).contains(&size) {
            return Err(Fault::params("pageSize must be between 1 and 100"));
        }
        let after = text(params, "statusTimestampAfter");
        let after_ms = if after.is_empty() {
            None
        } else {
            Some(
                millis(after)
                    .ok_or_else(|| Fault::params("statusTimestampAfter must be a valid ISO 8601 date string"))?,
            )
        };
        let page_token = text(params, "pageToken").to_owned();
        if !page_token.is_empty() && !STANDARD.decode(&page_token).is_ok_and(|raw| raw.contains(&b'|')) {
            return Err(Fault::params("Invalid page token format."));
        }
        let status = field(params, "status");
        let state = status
            .as_i64()
            .and_then(TaskState::from_number)
            .or_else(|| serde_json::from_value(status.clone()).ok());
        Ok(Self {
            status: state.filter(|s| *s != TaskState::Unspecified),
            context_id: text(params, "contextId").into(),
            include_artifacts: field(params, "includeArtifacts") == true,
            page_token,
            after_ms,
            page_size: size,
            history_length: super::handler::history_length(params),
        })
    }

    /// Apply the protocol's filters, ordering and cursor to visible snapshots.
    pub fn page(&self, mut tasks: Vec<Task>) -> TaskPage {
        tasks.retain(|t| self.matches(t));
        tasks.sort_unstable_by(|a, b| (stamp(b), &b.id).cmp(&(stamp(a), &a.id)));
        let total_size = tasks.len();
        let start = if self.page_token.is_empty() {
            0
        } else {
            tasks
                .iter()
                .position(|t| cursor(t) == self.page_token)
                .map_or(total_size, |i| i + 1)
        };
        let count = usize::try_from(self.page_size).unwrap_or(usize::MAX);
        let tasks: Vec<_> = tasks.into_iter().skip(start).take(count).collect();
        let next = if start.saturating_add(count) < total_size {
            tasks.last().map(cursor)
        } else {
            None
        };
        TaskPage {
            tasks,
            total_size,
            next_page_token: next.unwrap_or_default(),
        }
    }

    fn project(&self, name: &str, task: &Task) -> Value {
        let mut value = limited(name, task, self.history_length);
        if let Some(fields) = value.as_object_mut() {
            if self.include_artifacts {
                fields.entry("artifacts").or_insert_with(|| json!([]));
            } else {
                fields.remove("artifacts");
            }
        }
        value
    }

    fn matches(&self, task: &Task) -> bool {
        (self.context_id.is_empty() || self.context_id == task.context_id)
            && self.status.is_none_or(|state| task.state == state)
            && self
                .after_ms
                .is_none_or(|after| millis(stamp(task)).is_some_and(|t| t > after))
    }
}
impl Incoming {
    /// Apply history and artifact projections to a page, leaving the original records intact.
    pub fn page(&self, name: &str, query: &ListTasksRequest, page: TaskPage) -> Vec<u8> {
        let tasks: Vec<_> = page.tasks.iter().map(|task| query.project(name, task)).collect();
        self.result(
            json!({"tasks":tasks,"pageSize":query.page_size,"totalSize":page.total_size,
            "nextPageToken":page.next_page_token}),
        )
    }
}
fn millis(value: &str) -> Option<i64> {
    let (date, time) = value.split_once('T').unwrap_or((value, "00:00:00Z"));
    let (clock, offset) = zone(time)?;
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let padded = format!("{fraction}000");
    let value = format!("{date}T{clock}.{}Z", padded.get(..3)?);
    if !crate::observation::local::canonical_date(&value) {
        return None;
    }
    let read = |start, end| value.get(start..end)?.parse::<i64>().ok();
    let mut year = read(0, 4)?;
    let month = read(5, 7)?;
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let y = year.rem_euclid(400);
    let day = (153 * ((month + 9) % 12) + 2) / 5 + read(8, 10)? - 1;
    let days = era * 146097 + y * 365 + y / 4 - y / 100 + day - 719468;
    Some((((days * 24 + read(11, 13)?) * 60 + read(14, 16)? - offset) * 60 + read(17, 19)?) * 1000 + read(20, 23)?)
}
fn zone(time: &str) -> Option<(&str, i64)> {
    if let Some(clock) = time.strip_suffix('Z') {
        return Some((clock, 0));
    }
    let split = time.find(['+', '-'])?;
    let (clock, offset) = time.split_at(split);
    let (h, m) = offset.get(1..)?.split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    if h > 23 || m > 59 {
        return None;
    }
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    Some((clock, sign * i64::from(h * 60 + m)))
}
