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
    /// The time still available when an earlier task releases this worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) remaining_ms: Option<u32>,
}

/// The messages that start the runs of workers.
#[derive(Default)]
pub(super) struct Wakes {
    pub(super) deadlines: super::wake_deadlines::Deadlines,
    /// Workers whose active run was started by a message.
    pub(super) active: BTreeSet<MemberId>,
    /// Workers that got a message during their run. One that did not read it runs again.
    pub(super) late: BTreeSet<MemberId>,
}

impl Wakes {
    pub(super) fn forget(&mut self, member: MemberId) {
        self.deadlines.forget(member);
        self.active.remove(&member);
        self.late.remove(&member);
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn take_timers(
        &mut self,
    ) -> Vec<super::wake_deadlines::WakeTimer> {
        std::mem::take(&mut self.wakes.deadlines.effects)
    }

    pub(super) fn activation_budget(
        &mut self,
        (member, input): (MemberId, bool),
        (start, stamp): (&super::Stamp, Option<&super::Stamp>),
    ) -> Option<u32> {
        if input {
            None
        } else {
            self.wake_budget(member, stamp.or(Some(start)))
        }
    }

    pub(super) fn remaining(limit: u32, start: f64, now: Option<&super::Stamp>) -> u32 {
        let elapsed = now.map_or(0.0, |now| (now.monotonic_ms - start).max(0.0));
        let elapsed = std::time::Duration::try_from_secs_f64(elapsed / 1000.0).unwrap_or(std::time::Duration::MAX);
        limit.saturating_sub(u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX))
    }

    pub(in crate::run_engine::session::team_sessions) fn run_limit(&self, member: MemberId) -> Option<u32> {
        let worker = super::worker_id(member).ok()?;
        if self.members.worker(worker)?.answers_input() {
            return None;
        }
        let default = if self.answers_message(member) {
            self.delivery.operation_timeout_ms
        } else {
            self.worker_timeout_ms
        };
        self.members.input_limit(worker).or(default)
    }

    pub(in crate::run_engine::session::team_sessions) fn answers_message(&self, member: MemberId) -> bool {
        self.wakes.active.contains(&member)
    }

    /// The run ended before it read a message. The worker reads it in one more run of the
    /// same generation, so whoever waits for this generation gets the last result.
    pub(super) fn answer_late_mail(
        &mut self,
        (member, generation): (MemberId, Generation),
        remaining_ms: Option<u32>,
    ) -> Activation {
        self.timeline.pending_activation(member, false);
        self.wakes.active.insert(member);
        Activation {
            member,
            generation,
            wake: true,
            remaining_ms,
        }
    }

    pub(super) fn commit_followup(
        &mut self,
        (member, generation): (MemberId, Generation),
        model_followup: bool,
        remaining_ms: Option<u32>,
    ) -> Result<Activation, ManagedFault> {
        let trigger = if model_followup {
            Trigger::Input
        } else {
            Trigger::Message
        };
        self.members
            .commit_followup(super::worker_id(member)?, (generation, trigger))?;
        self.members.set_input_limit(super::worker_id(member)?, remaining_ms)?;
        self.timeline.pending_activation(member, model_followup);
        let wake = !model_followup;
        if wake {
            self.wakes.active.insert(member);
        }
        Ok(Activation {
            member,
            generation,
            wake,
            remaining_ms,
        })
    }
}
