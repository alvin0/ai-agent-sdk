//! Project progress from retained timestamps and opt-in activity.
mod event;
use super::{MemberId, ScheduleId, Stop};
use crate::js_json_utf16::{from_units, truncate, units};
pub use event::{TeamProgressEvent, TeamProgressMember, TeamProgressPhase};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Default)]
pub(in super::super) struct Activity {
    members: BTreeMap<MemberId, MemberActivity>,
}

#[derive(Default)]
struct MemberActivity {
    calls: u64,
    reported: u64,
    tool: String,
    argument_hint: Option<String>,
}

impl Activity {
    pub(in super::super) fn record(&mut self, id: MemberId, name: &str, arguments: Option<&serde_json::Value>) {
        let activity = self.members.entry(id).or_default();
        activity.calls = activity.calls.saturating_add(1);
        activity.tool = truncate(name, 80);
        activity.argument_hint = arguments.and_then(path_hint);
    }

    pub(in super::super) fn delivered(&mut self) {
        for member in self.members.values_mut() {
            member.reported = member.calls;
        }
    }

    pub(in super::super) fn remove(&mut self, member: MemberId) {
        self.members.remove(&member);
    }

    pub(in super::super) fn event<'a, T: Serialize + 'a>(
        &'a self,
        header: Header<'a>,
        members: impl Iterator<Item = Row<'a, T>>,
    ) -> Event<'a, T> {
        let mut text = header.reason.map_or_else(
            || "Worker progress: ".into(),
            |reason| format!("Progress updates stopped ({}). ", reason.label()),
        );
        let mut views = Vec::new();
        for row in members {
            if !views.is_empty() {
                text.push_str("; ");
            }
            let activity = self.members.get(&row.id);
            let calls = activity.map_or(0, |member| member.calls.saturating_sub(member.reported));
            let _ = write!(
                text,
                "{}: {}, {:.0}s, {} model calls, {} tools since last report",
                row.name,
                row.status,
                (row.elapsed_ms / 1000.0).round(),
                row.model_calls,
                calls,
            );
            let (last_tool, argument_hint) = activity.map_or((None, None), |member| {
                text.push_str("; ");
                text.push_str(&member.tool);
                text.push(' ');
                text.push_str(member.argument_hint.as_deref().unwrap_or_default());
                (Some(member.tool.as_str()), member.argument_hint.as_deref())
            });
            views.push(Member {
                snapshot: row.snapshot,
                elapsed_ms: row.elapsed_ms,
                tool_calls: calls,
                last_tool,
                argument_hint,
            });
        }
        Event {
            r#type: "team-progress",
            team_id: header.team_id,
            lead: header.lead,
            schedule_id: header.schedule,
            phase: if header.reason.is_some() {
                TeamProgressPhase::Stopped
            } else {
                TeamProgressPhase::Report
            },
            reason: header.reason,
            occurred_at: header.occurred_at,
            elapsed_ms: header.elapsed_ms,
            reports_sent: header.reports_sent,
            targets: header.targets,
            members: views,
            text,
        }
    }
}

pub(in super::super) struct Row<'a, T> {
    pub(in super::super) id: MemberId,
    pub(in super::super) snapshot: &'a T,
    pub(in super::super) name: &'a str,
    pub(in super::super) status: &'static str,
    pub(in super::super) elapsed_ms: f64,
    pub(in super::super) model_calls: u64,
}

pub(in super::super) struct Header<'a> {
    pub(in super::super) team_id: &'a str,
    pub(in super::super) lead: &'a str,
    pub(in super::super) schedule: ScheduleId,
    pub(in super::super) reason: Option<Stop>,
    pub(in super::super) occurred_at: &'a str,
    pub(in super::super) elapsed_ms: f64,
    pub(in super::super) reports_sent: u32,
    pub(in super::super) targets: Vec<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in super::super) struct Event<'a, T> {
    r#type: &'static str,
    team_id: &'a str,
    lead: &'a str,
    schedule_id: ScheduleId,
    phase: TeamProgressPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<Stop>,
    occurred_at: &'a str,
    elapsed_ms: f64,
    reports_sent: u32,
    targets: Vec<&'a str>,
    members: Vec<Member<'a, T>>,
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Member<'a, T> {
    #[serde(flatten)]
    snapshot: &'a T,
    elapsed_ms: f64,
    tool_calls: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_tool: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    argument_hint: Option<&'a str>,
}

fn path_hint(arguments: &serde_json::Value) -> Option<String> {
    let fields = arguments.as_object()?;
    let path = ["path", "file", "filename", "file_path"]
        .into_iter()
        .find_map(|field| fields.get(field).and_then(serde_json::Value::as_str))?;
    Some(from_units(
        units(&truncate(path, 120))
            .into_iter()
            .map(|unit| if unit < 32 { 32 } else { unit }),
    ))
}

#[cfg(test)]
mod tests {
    use super::{Activity, Header, MemberId, Row, ScheduleId, Stop, path_hint};
    use serde_json::json;

    #[test]
    fn publishes_only_path_hints_and_delta_of_acknowledged_tool_calls() -> Result<(), serde_json::Error> {
        let member = MemberId(1);
        let mut stats = Activity::default();
        let frame = || Header {
            team_id: "team",
            lead: "lead",
            schedule: ScheduleId(3),
            reason: None,
            occurred_at: "2026-01-01T00:00:00Z",
            elapsed_ms: 2000.0,
            reports_sent: 1,
            targets: vec!["worker"],
        };
        let snapshot = json!({"name":"worker"});
        let row = || {
            std::iter::once(Row {
                id: member,
                snapshot: &snapshot,
                name: "worker",
                status: "running",
                elapsed_ms: 1500.0,
                model_calls: 1,
            })
        };
        let arguments = json!({"filename":"check\nreport.txt","secret":"do not reveal"});
        stats.record(member, "read", Some(&arguments));
        let first = serde_json::to_value(stats.event(frame(), row()))?;
        assert_eq!(first.pointer("/members/0/toolCalls"), Some(&json!(1)));
        assert_eq!(
            first.pointer("/members/0/argumentHint"),
            Some(&json!("check report.txt"))
        );
        assert!(!first.to_string().contains("do not reveal"));
        assert_eq!(path_hint(&json!({"filename":"x".repeat(500)})), Some("x".repeat(120)));
        stats.delivered();
        let stopped = serde_json::to_value(stats.event(
            Header {
                reason: Some(Stop::Host),
                ..frame()
            },
            row(),
        ))?;
        assert_eq!(stopped.pointer("/members/0/toolCalls"), Some(&json!(0)));
        assert_eq!(
            stopped.get("text"),
            Some(&json!(concat!(
                "Progress updates stopped (host). worker: running, 2s, ",
                "1 model calls, 0 tools since last report; read check report.txt",
            )))
        );
        Ok(())
    }
}
