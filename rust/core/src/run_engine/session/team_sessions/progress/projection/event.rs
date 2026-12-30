//! Typed reports for a host that does not use the wire protocol.
use super::super::super::timeline::{Member, TeamMemberSnapshot};
use super::super::{ScheduleId, Stop};
use super::Event;
use serde::Serialize;

/// A report is acknowledged. A stop notification cannot restart a schedule.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamProgressPhase {
    /// Periodic update.
    Report,
    /// Final notification.
    Stopped,
}

/// Activity since the last successful delivery for a targeted member.
#[derive(Clone, Debug)]
pub struct TeamProgressMember {
    /// Current cumulative counters and status.
    pub snapshot: TeamMemberSnapshot,
    /// Active runtime in milliseconds.
    pub elapsed_ms: f64,
    /// Tool calls since the last acknowledged report.
    pub tool_calls: u64,
    /// Name of the most recent tool, if any.
    pub last_tool: Option<String>,
    /// A file or path hint capped at 120 UTF-16 units. No other arguments are included.
    pub argument_hint: Option<String>,
}

/// A progress publication sent to observers only. It is never passed to a model.
#[derive(Debug)]
pub struct TeamProgressEvent {
    /// Identity of this team.
    pub team_id: String,
    /// Address of the lead.
    pub lead: String,
    /// Schedule identity, retained across reports.
    pub schedule_id: ScheduleId,
    /// Report or final stop.
    pub phase: TeamProgressPhase,
    /// Absent on a periodic report.
    pub reason: Option<Stop>,
    /// Time of the event, in ISO 8601.
    pub occurred_at: String,
    /// Time since progress began, in milliseconds.
    pub elapsed_ms: f64,
    /// Includes this attempt on a report, counts successful deliveries only on a stop.
    pub reports_sent: u32,
    /// Selected member addresses.
    pub targets: Vec<String>,
    /// Per-member evidence for this publication.
    pub members: Vec<TeamProgressMember>,
    /// Human-readable rendering of this update.
    pub text: String,
}

impl From<Event<'_, Member>> for TeamProgressEvent {
    fn from(row: Event<'_, Member>) -> Self {
        Self {
            team_id: row.team_id.into(),
            lead: row.lead.into(),
            schedule_id: row.schedule_id,
            phase: row.phase,
            reason: row.reason,
            occurred_at: row.occurred_at.into(),
            elapsed_ms: row.elapsed_ms,
            reports_sent: row.reports_sent,
            targets: row.targets.into_iter().map(str::to_owned).collect(),
            members: row
                .members
                .into_iter()
                .map(|member| TeamProgressMember {
                    snapshot: member.snapshot.into(),
                    elapsed_ms: member.elapsed_ms,
                    tool_calls: member.tool_calls,
                    last_tool: member.last_tool.map(str::to_owned),
                    argument_hint: member.argument_hint.map(str::to_owned),
                })
                .collect(),
            text: row.text,
        }
    }
}
