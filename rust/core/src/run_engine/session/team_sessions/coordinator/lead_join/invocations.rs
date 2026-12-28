//! What a join of the lead remembers between its steps.
use super::super::{MemberId, WorkerTerminal};
use super::{Synthesis, WakeReason};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(transparent)]
pub(super) struct InvocationId(pub(super) u32);

#[derive(Default)]
pub(in super::super) struct Invocations {
    pub(super) next: u32,
    pub(super) active: Option<Invocation>,
    /// Why the last run that the team started for the lead failed. A later run clears it.
    pub(super) failure: Option<String>,
    /// Hosts that waited for the team when a run began. They follow that run.
    pub(super) displaced: BTreeSet<InvocationId>,
}

pub(super) struct Invocation {
    pub(super) id: InvocationId,
    pub(super) synthesis: Synthesis,
    pub(super) admitted: BTreeSet<MemberId>,
    pub(super) cancelling: Vec<MemberId>,
    pub(super) observed_notice_revision: u64,
    pub(super) interim: bool,
    pub(super) manual: bool,
    /// A caller's run opened this join. A host that only waits for the team reports no end of a run.
    pub(super) run: bool,
    pub(super) returned: bool,
    pub(super) timed_out: bool,
    /// The workers that this round of the join still waits for.
    pub(super) round: Option<BTreeSet<MemberId>>,
}

impl Invocation {
    /// A round waits for the workers that were at work when it began. Then the join looks at the lead.
    pub(super) fn round_ended(&mut self, working: &[MemberId]) -> bool {
        self.round.as_mut().is_none_or(|round| {
            round.retain(|member| working.contains(member));
            round.is_empty()
        })
    }

    pub(super) fn wake_reason(&mut self, synthesis: bool, revision: u64) -> WakeReason {
        let previous = std::mem::replace(&mut self.observed_notice_revision, revision);
        if synthesis {
            WakeReason::Synthesis
        } else if revision != previous {
            WakeReason::Settlement
        } else {
            WakeReason::Host
        }
    }
}

impl super::Coordinator {
    pub(super) fn open_round(&mut self) -> Result<(), super::ManagedFault> {
        if self
            .lead_join
            .active
            .as_ref()
            .is_some_and(|active| active.round.is_none())
        {
            let working = self.working()?.into_iter().collect();
            if let Some(active) = &mut self.lead_join.active {
                active.round = Some(working);
            }
        }
        Ok(())
    }
}

impl Invocations {
    pub(in super::super) fn active(&self) -> bool {
        self.active.is_some()
    }

    /// The run of a caller goes on until its workers have finished.
    pub(in super::super) fn runs(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.run)
    }

    pub(in super::super) fn record_outcome(&mut self, outcome: &WorkerTerminal) {
        if !matches!(outcome.reason, crate::run_engine::Reason::Aborted) {
            self.failure = outcome.failure();
        }
    }

    pub(in super::super) fn record(&mut self, member: MemberId) {
        if let Some(active) = &mut self.active {
            active.admitted.insert(member);
        }
    }
}
