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

    /// Recheck the hold after acquiring a session. Direct user turns bypass a pending wake.
    pub fn admission(&mut self, slot: u32, wake: bool) -> Result<Admission, Error> {
        self.active()?;
        let member = self.member(slot)?;
        if wake {
            use crate::team::wake;
            match wake::Admission::resolve(member.held(), !member.requested()) {
                wake::Admission::Held => return Ok(Admission::Pending),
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
