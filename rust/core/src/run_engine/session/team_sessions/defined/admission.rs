//! A host may hold a start while attaching state to a session. A wait receives only
//! the interruption for its own generation, independent of later holds.
use super::{Activity, Connected, Error, Local, TeamRole};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

/// A pending start. Drop it to release this particular hold. The team keeps only a weak reference.
#[derive(Debug)]
#[must_use = "drop the guard to allow pending work to start"]
pub struct StartHold {
    _owner: Arc<()>,
}

/// Result of checking admission under the coordinator lock.
pub enum Admission {
    /// The host must wait for a start hold to be released.
    Pending,
    /// Another turn has already covered the pending work.
    Covered,
    /// Ask the port for the outcome of a direct run that covered the pending input.
    Answered,
    /// The caller owns this run.
    Start(Activity),
}

#[derive(Default)]
pub(super) struct Signals {
    pending: Weak<()>,
    steer: Weak<AtomicBool>,
}

impl Local {
    pub(super) fn held(&self) -> bool {
        self.signals.pending.strong_count() > 0
    }

    pub(super) fn waiting(&mut self) -> Arc<AtomicBool> {
        let signal = Arc::new(AtomicBool::new(false));
        self.signals.steer = Arc::downgrade(&signal);
        signal
    }

    pub(super) fn idle(&self) -> bool {
        crate::team::coordination::leases::Work {
            running: self.running,
            preparing: self.held(),
            delivering: self.wake.is_some(),
        }
        .idle(!self.requested())
    }
}

impl Connected {
    /// Hold team-initiated work on this address until the latest guard is dropped.
    /// No hold is installed by default. Replacing a hold does not cancel active work.
    pub fn mark_pending(&mut self, name: &str) -> Result<StartHold, Error> {
        self.active()?;
        let member = self.member(self.local_named(name)?)?;
        let owner = Arc::new(());
        member.signals.pending = Arc::downgrade(&owner);
        Ok(StartHold { _owner: owner })
    }

    /// Signal new input to the current wait only. No input is injected by this operation.
    pub fn notify_steer(&mut self, name: &str) -> Result<(), Error> {
        self.active()?;
        let slot = self.local_named(name)?;
        let member = self.member(slot)?;
        let lead = member.role == TeamRole::Lead;
        if let Some(signal) = std::mem::take(&mut member.signals.steer).upgrade() {
            signal.store(true, Ordering::Release);
        }
        if lead {
            self.timeline.informed();
        }
        Ok(())
    }

    /// Does the owner still hold this member's pending start?
    pub fn held(&self, slot: u32) -> Result<bool, Error> {
        Ok(self.local(slot)?.held())
    }

    /// Capture a wake generation before waiting on application callbacks.
    pub fn outstanding(&self, slot: u32) -> Result<WakeGeneration, Error> {
        Ok(WakeGeneration(self.local(slot)?.wakes.requested()))
    }

    /// A direct run consumed this generation. A message arriving while inspecting it remains queued.
    pub fn answered(
        &mut self,
        slot: u32,
        through: WakeGeneration,
        answer: Option<super::HostOutcome>,
    ) -> Result<(), Error> {
        let member = self.member(slot)?;
        if member.requested() {
            member.wakes.consume(through.0);
            if let Some(outcome) = answer {
                member.error = outcome.error().map(str::to_owned);
                member.outcome = Some(outcome);
            }
        }
        Ok(())
    }

    /// Recheck the hold after acquiring a session. Direct user turns bypass a pending wake.
    pub fn admission(&mut self, slot: u32, wake: bool) -> Result<Admission, Error> {
        self.admit(slot, wake, true)
    }

    /// Retry if the mailbox changed while the application was checking its input.
    pub fn admit_port(&mut self, slot: u32, through: &WakeGeneration, unanswered: bool) -> Result<Admission, Error> {
        if self.local(slot)?.wakes.requested() > through.0 {
            return Ok(Admission::Pending);
        }
        self.admit(slot, true, unanswered)
    }

    fn admit(&mut self, slot: u32, wake: bool, unanswered: bool) -> Result<Admission, Error> {
        self.active()?;
        if !wake && self.local(slot)?.running {
            self.busy(slot, false)?;
        }
        let member = self.member(slot)?;
        if wake {
            use crate::team::wake;
            match wake::Admission::resolve(member.held() || member.running, !member.requested() || !unanswered) {
                wake::Admission::Held => return Ok(Admission::Pending),
                wake::Admission::Covered if member.requested() => return Ok(Admission::Answered),
                wake::Admission::Covered => return Ok(Admission::Covered),
                wake::Admission::Start => {}
            }
        }
        let Some(action) = member.begin(wake) else {
            return Ok(Admission::Covered);
        };
        self.publish(action.observer.start(&action.member));
        Ok(Admission::Start(action))
    }
}

/// Opaque watermark separating incoming messages from a prior turn.
pub struct WakeGeneration(f64);
