//! Owned views of the coordinator's timeline for observers outside a member run.
pub use self::{Role as TeamRole, State as TeamMemberStatus};
use super::{Member, Snapshot, Timeline, WireFault, encode};
pub use crate::run_engine::report::CoverageCounts as UsageCoverage;
use crate::run_engine::session::Stamp;
use serde::Serialize;

pub use crate::run_engine::report::OwnedUsageReport as RunUsageReport;

/// The state and cumulative bill of one member. Active runs contribute only once settled.
#[derive(Clone, Debug)]
pub struct TeamMemberSnapshot {
    /// Team address.
    pub name: String,
    /// Identity of this member's agent.
    pub agent_id: String,
    /// Conversation, absent for peers without a local session.
    pub conversation_id: Option<String>,
    /// Lead or peer.
    pub role: TeamRole,
    /// False when the team has retained a detached member's bill.
    pub attached: bool,
    /// Latest lifecycle state.
    pub status: TeamMemberStatus,
    /// Time of admission, in ISO 8601.
    pub attached_at: String,
    /// Most recent start time. Absent before the first run.
    pub started_at: Option<String>,
    /// Most recent settlement, if any.
    pub settled_at: Option<String>,
    /// Completed work in milliseconds.
    pub duration_ms: f64,
    /// Number of requests made by the member.
    pub model_calls: u64,
    /// Number of runs started, including wake-ups.
    pub runs: u64,
    /// Runs that have started but not yet settled.
    pub active_runs: u64,
    /// Combined bill, absent until the first settlement.
    pub usage: Option<RunUsageReport>,
}

impl From<&Member> for TeamMemberSnapshot {
    fn from(row: &Member) -> Self {
        Self {
            name: row.name.clone(),
            agent_id: row.agent_id.clone(),
            conversation_id: row.conversation_id.clone(),
            role: row.role,
            attached: row.attached,
            status: row.status,
            attached_at: row.attached_at.clone(),
            started_at: row.started_at.clone(),
            settled_at: row.settled_at.clone(),
            duration_ms: row.duration_ms,
            model_calls: row.model_calls,
            runs: row.runs,
            active_runs: row.active_runs,
            usage: row.usage.clone(),
        }
    }
}

/// An immutable point in the team timeline, including retained member records.
#[derive(Clone, Debug)]
pub struct TeamSnapshot {
    /// Version of this view. Currently one.
    pub schema_version: u8,
    /// Identity of the team.
    pub team_id: String,
    /// Parent identity. Absent for a top-level team.
    pub parent_team_id: Option<String>,
    /// Nesting depth, starting at zero.
    pub depth: u64,
    /// Last timeline sequence at capture.
    pub sequence: u64,
    /// Capture time in ISO 8601.
    pub occurred_at: String,
    /// Time since opening, in milliseconds.
    pub elapsed_ms: f64,
    /// Lead and workers in admission order.
    pub members: Vec<TeamMemberSnapshot>,
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn owned(&self, team_id: &str, stamp: &Stamp) -> TeamSnapshot {
        let view = self.view(team_id, stamp);
        TeamSnapshot {
            schema_version: view.schema_version,
            team_id: view.team_id.to_owned(),
            parent_team_id: view.ancestry.parent_team_id.clone(),
            depth: view.ancestry.depth,
            sequence: view.sequence,
            occurred_at: view.occurred_at.to_owned(),
            elapsed_ms: view.elapsed_ms,
            members: view.members.into_iter().map(TeamMemberSnapshot::from).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
/// A lead orchestrates work. A peer works on its own assignment.
pub enum Role {
    /// The single lead.
    Lead,
    /// A worker or attached peer.
    Peer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
/// A team member’s latest observed state.
pub enum State {
    /// Waiting for a slot.
    Pending,
    /// Available for new input.
    Idle,
    /// Work is active.
    Running,
    /// Last assignment completed.
    Completed,
    /// Last assignment failed.
    Failed,
    /// Last assignment was cancelled.
    Cancelled,
    /// A deadline expired.
    Timeout,
    /// The host has no known outcome.
    Unknown,
}

impl State {
    pub(super) const fn label(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::Unknown => "unknown",
        }
    }
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn snapshot(
        &self,
        team_id: &str,
        stamp: &Stamp,
    ) -> Result<String, WireFault> {
        encode(&self.view(team_id, stamp))
    }

    fn view<'a>(&'a self, team_id: &'a str, stamp: &'a Stamp) -> Snapshot<'a> {
        Snapshot {
            schema_version: 1,
            team_id,
            ancestry: &self.ancestry,
            occurred_at: &stamp.at,
            sequence: self.sequence,
            elapsed_ms: (stamp.monotonic_ms - self.origin).max(0.0),
            // A reservation is not a member. Keep former members for their historical usage.
            members: self
                .members
                .values()
                .filter(|member| !member.admission.awaiting())
                .map(Box::as_ref)
                .collect(),
        }
    }
}
