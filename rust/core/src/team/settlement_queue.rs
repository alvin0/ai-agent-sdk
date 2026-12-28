//! Retain worker results until the lead can consume them.
use super::{compact_results, managed_settlements::format_report};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

const MAX_RESULTS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct SettlementId(pub(crate) u64);

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Status {
    Completed,
    Failed,
    Timeout,
    Cancelled,
}

#[derive(Clone)]
pub(crate) struct Report {
    pub(crate) id: SettlementId,
    pub(crate) worker: String,
    pub(crate) status: Status,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) structured: Option<Value>,
}

#[derive(Serialize)]
struct CompactReport<'a, S> {
    worker: &'a str,
    status: &'a S,
    #[serde(flatten)]
    fields: CompactFields<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CompactFields<'a> {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured_preview: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Notice {
    #[serde(skip)]
    pub(crate) settlements: Vec<SettlementId>,
    pub(crate) sender: String,
    pub(crate) workers: Vec<String>,
    pub(crate) text: String,
}

#[derive(Default)]
pub(crate) struct SettlementQueue {
    pending: BTreeMap<usize, Arc<Report>>,
    reserved: HashMap<SettlementId, (usize, Arc<Report>)>,
    claimed: HashSet<SettlementId>,
    /// The places of workers that ended a run and work again before the lead was told.
    held: HashMap<String, usize>,
}

impl SettlementQueue {
    /// The next report of this worker takes the place that its last run has earned.
    pub(crate) fn hold_place(&mut self, worker: &str, order: usize) {
        self.held.entry(worker.into()).or_insert(order);
    }

    /// The lead has looked for reports. Nobody keeps an earlier place after that.
    pub(crate) fn forget_places(&mut self) {
        self.held.clear();
    }

    /// Who comes first, a worker with a report or one that works again.
    fn first(&self) -> Option<&str> {
        let reports = self.pending.iter().map(|(place, row)| (*place, row.worker.as_str()));
        let held = self.held.iter().map(|(worker, place)| (*place, worker.as_str()));
        reports.chain(held).min().map(|(_, worker)| worker)
    }

    pub(crate) fn push(&mut self, order: usize, report: Arc<Report>, reserved: bool) {
        self.place(order, report, reserved);
    }

    /// A worker that settles again before its lead was told has one report, in its first place.
    pub(crate) fn supersede(&mut self, previous: SettlementId, (order, report): (usize, Arc<Report>), reserved: bool) {
        let place = self
            .pending
            .iter()
            .find_map(|(place, row)| (row.id == previous).then_some(*place));
        if let Some(place) = place {
            self.pending.remove(&place);
            self.claimed.remove(&previous);
        }
        self.place(place.unwrap_or(order), report, reserved);
    }

    fn place(&mut self, order: usize, report: Arc<Report>, reserved: bool) {
        let order = self.held.remove(&report.worker).map_or(order, |held| held.min(order));
        if reserved {
            self.reserved.insert(report.id, (order, report));
        } else {
            self.pending.insert(order, report);
        }
    }

    pub(crate) fn release(&mut self, id: SettlementId) {
        if let Some((order, report)) = self.reserved.remove(&id) {
            self.pending.insert(order, report);
        }
    }

    /// The result reader can claim a status before the next lead-ready boundary.
    pub(crate) fn claim(&mut self, id: SettlementId) {
        self.reserved.remove(&id);
        if self.pending.values().any(|row| row.id == id) {
            self.claimed.insert(id);
        }
    }

    /// Whether a report waits that nobody has read. A claimed one stays queued until the next flush.
    pub(crate) fn pending(&self) -> bool {
        self.pending.values().any(|row| !self.claimed.contains(&row.id))
    }

    /// The workers whose reports wait for the lead.
    pub(crate) fn senders(&self) -> impl Iterator<Item = &str> {
        let unread = self.pending.values().filter(|row| !self.claimed.contains(&row.id));
        unread.map(|row| row.worker.as_str())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// The workers that the next notice is about.
    pub(crate) fn next_workers(&self) -> impl Iterator<Item = &str> {
        self.pending.values().take(MAX_RESULTS).map(|row| row.worker.as_str())
    }

    pub(crate) fn prepare(
        &self,
        remaining: Option<&str>,
        message_limit: u32,
    ) -> serde_json::Result<(usize, Option<Notice>)> {
        let count = self.pending.len().min(MAX_RESULTS);
        let rows = self
            .pending
            .values()
            .take(count)
            .filter(|row| !self.claimed.contains(&row.id))
            .collect::<Vec<_>>();
        let result = self
            .first()
            .filter(|_| !rows.is_empty())
            .map(|first| {
                let count_value = u32::try_from(count).unwrap_or_default();
                let budget =
                    crate::interop::managed_settlement_budget(f64::from(message_limit), f64::from(count_value));
                let reports = rows
                    .iter()
                    .map(|row| compact(row, budget))
                    .collect::<serde_json::Result<Vec<_>>>()?;
                let content = format!("[{}]", reports.join(","));
                let text = format_report(&content, remaining, self.pending.len() - count);
                Ok::<_, serde_json::Error>(Notice {
                    settlements: rows.iter().map(|row| row.id).collect(),
                    sender: first.to_owned(),
                    workers: rows.iter().map(|row| row.worker.clone()).collect(),
                    text,
                })
            })
            .transpose()?;
        Ok((count, result))
    }

    pub(crate) fn commit(&mut self, count: usize) {
        self.held.clear();
        for _ in 0..count {
            let Some((_, row)) = self.pending.pop_first() else {
                break;
            };
            self.claimed.remove(&row.id);
        }
    }

    #[cfg(test)]
    fn take(&mut self, remaining: &[&str], message_limit: u32) -> serde_json::Result<Option<Notice>> {
        let pending = (!remaining.is_empty())
            .then(|| serde_json::to_string(remaining))
            .transpose()?;
        let (count, notice) = self.prepare(pending.as_deref(), message_limit)?;
        self.commit(count);
        Ok(notice)
    }
}

fn compact(report: &Report, maximum: f64) -> serde_json::Result<String> {
    let fields = compact_fields(
        (&report.text, report.error.as_deref(), report.structured.as_ref()),
        maximum,
    )?;
    serde_json::to_string(&CompactReport {
        worker: &report.worker,
        status: &report.status,
        fields,
    })
}

/// A row of a wait result, as the tools of the legacy surface show it.
pub(crate) fn wait_row(
    worker: &str,
    status: impl Serialize,
    (text, error, structured): (&str, Option<&str>, Option<&Value>),
    maximum: f64,
) -> serde_json::Result<Value> {
    let fields = compact_fields((text, error, structured), maximum)?;
    serde_json::to_value(CompactReport {
        worker,
        status: &status,
        fields,
    })
}

/// The same row for the lean tools.
pub(crate) fn lean_row(row: &Value) -> Value {
    super::surface_model::batch::model_result(row)
}

fn compact_fields<'a>(
    (text, error, structured): (&str, Option<&str>, Option<&'a Value>),
    maximum: f64,
) -> serde_json::Result<CompactFields<'a>> {
    let encoded_structured = structured.map(serde_json::to_string).transpose()?;
    compact_results::compact(maximum, |budget| {
        let budget = budget.to_string().parse().unwrap_or(usize::MAX);
        let preview = encoded_structured
            .as_deref()
            .filter(|value| !compact_results::fits(value, budget));
        let fields = CompactFields {
            text: compact_results::shorten_text(text, budget),
            error: error.map(|value| compact_results::shorten_text(value, budget)),
            structured: preview.is_none().then_some(structured).flatten(),
            structured_truncated: preview.map(|_| true),
            structured_preview: preview.map(|value| compact_results::shorten_text(value, budget)),
        };
        let encoded = serde_json::to_string(&fields)?;
        let bytes = crate::js_json_utf16::decode_with(encoded, true).len();
        Ok((fields, bytes))
    })
}

#[cfg(test)]
mod tests {
    use super::{Arc, Report, SettlementId, SettlementQueue, Status};

    fn report(id: u64) -> Report {
        Report {
            id: SettlementId(id),
            worker: format!("worker_{id}"),
            status: Status::Completed,
            text: format!("Result {id}"),
            error: None,
            structured: None,
        }
    }

    #[test]
    fn immediately_available_lead_keeps_one_notice_per_settlement() -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = SettlementQueue::default();
        queue.push(1, Arc::new(report(1)), false);
        let first = queue.take(&["worker_2", "worker_3"], 49152)?.ok_or("Missing notice")?;
        assert_eq!(first.workers, ["worker_1"]);
        assert!(first.text.contains(r#"remaining: ["worker_2","worker_3"]"#));
        queue.push(2, Arc::new(report(2)), false);
        assert!(
            queue
                .take(&["worker_3"], 49152)?
                .is_some_and(|second| second.workers == ["worker_2"])
        );
        queue.push(3, Arc::new(report(3)), false);
        assert!(
            queue
                .take(&[], 49152)?
                .is_some_and(|third| third.text.contains("All workers settled"))
        );
        Ok(())
    }

    #[test]
    fn a_worker_that_settles_again_has_one_report_in_its_first_place() -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = SettlementQueue::default();
        queue.push(1, Arc::new(report(1)), false);
        queue.push(2, Arc::new(report(2)), false);
        let again = Report {
            worker: "worker_1".into(),
            ..report(3)
        };
        queue.supersede(SettlementId(1), (3, Arc::new(again)), false);
        let notice = queue.take(&[], 49152)?.ok_or("Missing notice")?;
        assert_eq!(notice.settlements, [SettlementId(3), SettlementId(2)]);
        assert_eq!(notice.workers, ["worker_1", "worker_2"]);
        queue.supersede(SettlementId(3), (4, Arc::new(report(4))), true);
        assert!(queue.take(&[], 49152)?.is_none());
        queue.release(SettlementId(4));
        assert!(queue.take(&[], 49152)?.is_some());
        Ok(())
    }

    #[test]
    fn a_cancelled_wait_releases_its_report_in_settlement_order() -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = SettlementQueue::default();
        queue.push(1, Arc::new(report(1)), true);
        queue.push(2, Arc::new(report(2)), true);
        queue.push(3, Arc::new(report(3)), false);
        queue.claim(SettlementId(2));
        queue.release(SettlementId(1));
        let first = queue.take(&[], 49152)?.ok_or("Missing released notice")?;
        assert_eq!(first.workers, ["worker_1", "worker_3"]);
        assert!(queue.take(&[], 49152)?.is_none());
        Ok(())
    }

    #[test]
    fn deferred_notices_keep_wire_order_and_exclude_claimed_results() -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = SettlementQueue::default();
        for id in 1..=12 {
            queue.push(usize::try_from(id)?, Arc::new(report(id)), false);
        }
        queue.claim(SettlementId(2));
        let first = queue.take(&[], 49152)?.ok_or("Missing grouped notice")?;
        assert_eq!(
            first.workers,
            [
                "worker_1", "worker_3", "worker_4", "worker_5", "worker_6", "worker_7", "worker_8"
            ]
        );
        assert!(first.text.contains("4 more worker reports follow."));
        assert!(!first.text.contains("Result 2\""));
        let last = queue.take(&[], 49152)?.ok_or("Missing final notice")?;
        assert_eq!(last.workers, ["worker_9", "worker_10", "worker_11", "worker_12"]);
        assert!(last.text.contains("All workers settled"));
        assert!(queue.take(&[], 49152)?.is_none());
        Ok(())
    }
}
