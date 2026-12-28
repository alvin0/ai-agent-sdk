//! The event of a synthesis budget that is used up.
use super::{Stamp, Timeline};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct BudgetEvent<'a> {
    #[serde(rename = "type")]
    event_type: &'static str,
    kind: &'static str,
    schema_version: u8,
    team_id: &'a str,
    #[serde(flatten)]
    ancestry: super::observe::Ancestry,
    sequence: u64,
    occurred_at: &'a str,
    elapsed_ms: f64,
    member: &'a str,
    budget: &'static str,
    action: &'static str,
    used: u8,
    limit: u8,
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn synthesis_exhausted<'a>(
        &mut self,
        (team_id, member): (&'a str, &'a str),
        (used, limit): (u8, u8),
        stamp: &'a Stamp,
    ) -> BudgetEvent<'a> {
        self.record();
        BudgetEvent {
            event_type: "team-timeline",
            kind: "budget",
            schema_version: 1,
            team_id,
            ancestry: self.ancestry.clone(),
            sequence: self.sequence,
            occurred_at: &stamp.at,
            elapsed_ms: (stamp.monotonic_ms - self.origin).max(0.0),
            member,
            budget: "synthesis",
            action: "exhausted",
            used,
            limit,
        }
    }
}
