//! Resident subscribers get the same records, before wire encoding.
use super::super::super::resident::AgentTeamEvent;
use super::super::super::resident::RunUsageReport;
use super::{Item, ReportUse};
use serde::Serialize;

/// A worker's charge. Rust members always provide an engine report when they return usage.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct TeamSettlementUsage {
    #[serde(skip)]
    run_id: Option<String>,
    usage: ReportUse,
}

impl TeamSettlementUsage {
    /// Associate a run with an external result. This is evidence for the worker-settled
    /// event only. It does not add a second charge to the team's running totals.
    pub fn new(run_id: impl Into<String>, usage: RunUsageReport) -> Self {
        Self::engine(Some(run_id.into()), usage)
    }

    /// Identity of the reported run. A result inferred without a run id may omit it.
    pub fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }

    pub(in crate::run_engine::session::team_sessions) fn engine(run_id: Option<String>, usage: RunUsageReport) -> Self {
        Self {
            run_id,
            usage: ReportUse::Engine(Box::new(usage)),
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn host(
        run_id: String,
        usage: Box<serde_json::value::RawValue>,
    ) -> Self {
        Self {
            run_id: Some(run_id),
            usage: ReportUse::Host(usage),
        }
    }

    /// The worker's single run, including incomplete usage. Opaque external host records have no typed view.
    pub fn report(&self) -> Option<&RunUsageReport> {
        match &self.usage {
            ReportUse::Engine(report) => Some(report),
            ReportUse::Host(_) => None,
        }
    }
}

/// One timeline publication. Use its sequence to detect lag and order records within this team.
#[derive(Debug)]
pub struct TeamTimelineEvent {
    /// Schema identifier. Currently one.
    pub schema_version: u8,
    /// Team that owns this sequence.
    pub team_id: String,
    /// Absent for a top-level team.
    pub parent_team_id: Option<String>,
    /// Nesting level, starting at zero.
    pub depth: u64,
    /// Monotonic within this team.
    pub sequence: u64,
    /// Time of this transition in ISO 8601.
    pub occurred_at: String,
    /// Milliseconds since the team opened.
    pub elapsed_ms: f64,
    /// Host-visible details of the transition.
    pub data: Item,
}

impl super::super::Timeline {
    pub(in crate::run_engine::session::team_sessions) fn drain(&mut self, team_id: &str) -> Vec<AgentTeamEvent> {
        self.flush_starts();
        std::mem::take(&mut self.publication.pending)
            .into_iter()
            .map(|entry| match entry {
                super::Pending::Attached(member) => AgentTeamEvent::MemberAttached(member),
                super::Pending::Message(record) => AgentTeamEvent::MessageAccepted((&record).into()),
                super::Pending::Timeline(row) => AgentTeamEvent::Timeline(std::sync::Arc::new(TeamTimelineEvent {
                    schema_version: 1,
                    team_id: team_id.to_owned(),
                    parent_team_id: self.ancestry.parent_team_id.clone(),
                    depth: self.ancestry.depth,
                    sequence: row.sequence,
                    occurred_at: row.occurred_at,
                    elapsed_ms: row.elapsed_ms,
                    data: row.item,
                })),
            })
            .collect()
    }
}
