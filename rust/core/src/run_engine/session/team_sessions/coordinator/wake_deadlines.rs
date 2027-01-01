//! One operation covers waiting for an occupied mailbox and answering its mail.
use super::{Coordinator, Generation, ManagedFault, MemberId, Stamp, TeamRun, WireFault, worker_id};
use crate::run_engine::Fault;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Opaque identity of one worker task or wake. Reusing an address cannot reuse this clock.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct WakeClock(u32);

/// Arm or cancel one timer. No timers are issued without the corresponding limit.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeTimer {
    /// Key to return if this timer fires.
    pub clock: WakeClock,
    /// A missing delay retires the timer.
    pub after_ms: Option<u32>,
}

#[derive(Default)]
pub(super) struct Deadlines {
    next: u32,
    tasks: BTreeMap<WakeClock, (MemberId, Generation)>,
    timers: BTreeMap<(MemberId, Generation), WakeClock>,
    waiting: BTreeMap<WakeClock, MemberId>,
    armed: BTreeMap<MemberId, (WakeClock, f64)>,
    active: BTreeMap<MemberId, f64>,
    pub(in crate::run_engine::session::team_sessions) effects: Vec<WakeTimer>,
}

impl Deadlines {
    fn reserve(&mut self, limit: u32) -> Result<WakeClock, ManagedFault> {
        self.next = self.next.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        let clock = WakeClock(self.next);
        self.effects.push(WakeTimer {
            clock,
            after_ms: Some(limit),
        });
        Ok(clock)
    }

    fn arm(&mut self, member: MemberId, start: &Stamp, limit: u32) -> Result<(), ManagedFault> {
        if self.armed.contains_key(&member) || self.active.contains_key(&member) {
            return Ok(());
        }
        let clock = self.reserve(limit)?;
        self.armed.insert(member, (clock, start.monotonic_ms));
        self.waiting.insert(clock, member);
        Ok(())
    }

    pub(super) fn forget(&mut self, member: MemberId) {
        self.stop(member);
        let mut retired = Vec::new();
        self.timers.retain(|(id, _), clock| {
            if member == *id {
                retired.push(*clock);
            }
            member != *id
        });
        for clock in retired {
            self.tasks.remove(&clock);
            self.effects.push(WakeTimer { clock, after_ms: None });
        }
    }

    pub(super) fn stop(&mut self, member: MemberId) {
        self.active.remove(&member);
        self.disarm(member);
    }

    fn disarm(&mut self, member: MemberId) -> Option<f64> {
        let (clock, start) = self.armed.remove(&member)?;
        self.waiting.remove(&clock);
        self.effects.push(WakeTimer { clock, after_ms: None });
        Some(start)
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn timed_wakes(&self) -> bool {
        self.delivery.operation_timeout_ms.is_some()
    }

    /// Transfer ownership of the pending clock to the active run. More messages
    /// can extend this loop, but never extend its time limit.
    pub(in crate::run_engine::session::team_sessions) fn wake_budget(
        &mut self,
        member: MemberId,
        stamp: Option<&Stamp>,
    ) -> Option<u32> {
        let ms = self.delivery.operation_timeout_ms?;
        let clocks = &mut self.wakes.deadlines;
        let origin = clocks.disarm(member).or_else(|| stamp.map(|s| s.monotonic_ms))?;
        let start = *clocks.active.entry(member).or_insert(origin);
        Some(Self::remaining(ms, start, stamp))
    }

    pub(super) fn wait_for_lead(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        if let Some(ms) = self.delivery.operation_timeout_ms {
            self.wakes.deadlines.arm(MemberId::LEAD, stamp, ms)?;
        }
        Ok(())
    }

    pub(super) fn late_mail(&mut self, member: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        if let Some(ms) = self.delivery.operation_timeout_ms
            && !self.answers_message(member)
        {
            self.wakes.deadlines.arm(member, stamp, ms)?;
        }
        self.wakes.late.insert(member);
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn wake_elapsed(&mut self, clock: WakeClock) -> Option<String> {
        let member = self.wakes.deadlines.waiting.remove(&clock)?;
        self.wakes.deadlines.armed.remove(&member);
        if self.closing {
            return None;
        }
        if member == MemberId::LEAD {
            self.lead_wake_pending = false;
            self.lead_run.messaged = false;
            self.lead_run.owed = false;
        } else if !self.wakes.late.remove(&member) {
            return None;
        }
        Some(self.member_name(member).ok()?.to_owned())
    }
}

/// A stale clock or a queued expiry needs no cancellation.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) enum Expiry {
    Wake(String),
    Interrupt(MemberId),
    Done,
}

impl Coordinator {
    pub(super) fn arm_input(&mut self, member: MemberId, generation: Generation) -> Result<(), ManagedFault> {
        if let Some(ms) = self.worker_timeout_ms {
            let deadlines = &mut self.wakes.deadlines;
            let clock = deadlines.reserve(ms)?;
            deadlines.tasks.insert(clock, (member, generation));
            deadlines.timers.insert((member, generation), clock);
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn retire_input_clock(&mut self, key: (MemberId, Generation)) {
        let deadlines = &mut self.wakes.deadlines;
        if let Some(clock) = deadlines.timers.remove(&key) {
            deadlines.tasks.remove(&clock);
            deadlines.effects.push(WakeTimer { clock, after_ms: None });
        }
    }
}

impl TeamRun {
    /// One task timer follows its generation through admission and delivery.
    /// A queued timeout does not stop the worker's preceding generation.
    pub(in crate::run_engine::session::team_sessions) fn elapsed(
        &mut self,
        clock: WakeClock,
        stamp: &Stamp,
    ) -> Result<Expiry, ManagedFault> {
        use super::super::wait_model_inputs::Retirement;
        let Some(owner) = self.managed.as_mut().filter(|m| !m.closing) else {
            return Ok(Expiry::Done);
        };
        let Some(key) = owner.wakes.deadlines.tasks.remove(&clock) else {
            return Ok(owner.wake_elapsed(clock).map_or(Expiry::Done, Expiry::Wake));
        };
        owner.wakes.deadlines.timers.remove(&key);
        let (member, generation) = key;
        let worker = worker_id(member)?;
        if owner.members.generation(worker) == Some(generation) {
            if let Some(Some(outcome)) = self.observations.get_mut(&member) {
                outcome.timeout_ms = owner.worker_timeout_ms;
                return Ok(Expiry::Done);
            }
            return Ok(Expiry::Interrupt(member));
        }
        if owner.model_inputs.expire(member, generation) {
            let report =
                owner
                    .members
                    .queued_timeout(worker, generation, super::super::resident::WORKER_TIMEOUT_TEXT)?;
            self.retire_input_report(key, Retirement::Expired(std::sync::Arc::new(report)), Some(stamp))?;
        }
        Ok(Expiry::Done)
    }
}
