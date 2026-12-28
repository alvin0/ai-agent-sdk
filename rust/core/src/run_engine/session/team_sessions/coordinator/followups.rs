//! Publish a worker's pending activation at the next team boundary.
use super::{Coordinator, Generation, ManagedFault, MemberId};
use crate::run_engine::session::managed_members::Trigger;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Activation {
    pub(super) member: MemberId,
    pub(super) generation: Generation,
    /// The team starts this run for a message. An input of the lead is not a wake.
    pub(super) wake: bool,
}

/// The messages that start the runs of workers.
#[derive(Default)]
pub(super) struct Wakes {
    /// Workers whose active run was started by a message.
    pub(super) active: BTreeSet<MemberId>,
    /// Workers that got a message during their run. One that did not read it runs again.
    pub(super) late: BTreeSet<MemberId>,
}

impl Wakes {
    pub(super) fn forget(&mut self, member: MemberId) {
        self.active.remove(&member);
        self.late.remove(&member);
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn answers_message(&self, member: MemberId) -> bool {
        self.wakes.active.contains(&member)
    }

    /// The run ended before it read a message. The worker reads it in one more run of the
    /// same generation, so whoever waits for this generation gets the last result.
    pub(super) fn answer_late_mail(&mut self, (member, generation): (MemberId, Generation)) -> Activation {
        self.timeline.pending_activation(member, false);
        self.wakes.active.insert(member);
        Activation {
            member,
            generation,
            wake: true,
        }
    }

    pub(super) fn commit_followup(
        &mut self,
        (member, generation): (MemberId, Generation),
        model_followup: bool,
    ) -> Result<Activation, ManagedFault> {
        let trigger = if model_followup {
            Trigger::Input
        } else {
            Trigger::Message
        };
        self.members
            .commit_followup(super::worker_id(member)?, (generation, trigger))?;
        self.timeline.pending_activation(member, model_followup);
        let wake = !model_followup;
        if wake {
            self.wakes.active.insert(member);
        }
        Ok(Activation {
            member,
            generation,
            wake,
        })
    }
}
