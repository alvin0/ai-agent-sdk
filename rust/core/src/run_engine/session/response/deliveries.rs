//! What the reports of a run say about deliveries when its turn is over.
use super::super::Active;
use super::operation_counts;
use crate::run_engine::{Outcome, Phase, report::Delivery};

#[derive(Default)]
pub(in crate::run_engine::session) struct TeamReporting {
    pub(in crate::run_engine::session) model_checkpoints: u64,
    pub(super) delivery: Option<Delivery>,
}

/// The consumer hears of the end of the turn before the hooks hear of the end of the session.
pub(in crate::run_engine::session) fn settle_told_end(active: &mut Active) {
    if active.run.told_end().is_none() {
        return;
    }
    let phase = std::mem::replace(&mut active.run.phase, Phase::Finished);
    if let Phase::Notifying(pending) = &phase {
        settle_deliveries(active, pending.outcome());
    }
    active.run.phase = phase;
}

pub(in crate::run_engine::session) fn settle_deliveries(active: &mut Active, outcome: Option<&Outcome>) {
    if let Some(outcome) = outcome {
        finalize_team_report(active, outcome);
    }
    if let Some(observer) = &active.observation {
        let delivery = observer.delivery();
        for model in &mut active.model_calls {
            model.delivery.clone_from(&delivery);
        }
    }
}

fn finalize_team_report(active: &mut Active, outcome: &Outcome) {
    let Some(team) = active.team_reporting.as_ref() else {
        return;
    };
    let model_checkpoints = team.model_checkpoints;
    // The legacy team turns these internal checkpoint and turn-end actions into
    // host hooks. The owned coordinator accounts for the same lifecycle work here.
    if team.delivery.is_none() {
        let tool_checkpoints = active.run.dispatched_tools;
        let internal = model_checkpoints + tool_checkpoints + 1;
        active.run.tallies.hooks.record_successes(internal);
    }
    let delivery = operation_counts(active, outcome).detached_team_delivery();
    for call in &mut active.model_calls {
        call.delivery.clone_from(&delivery);
    }
    if let Some(team) = &mut active.team_reporting {
        team.delivery = Some(delivery);
    }
}
