//! Synchronize pending member starts with the session port and wake deadline.
use super::{AgentTeam, Error, Shared, resident, run::Port};
use tokio::sync::{MutexGuard, watch};

/// A team wake is held until its latest pending start is released. Drop this guard to release it.
/// Replacing a guard is safe. A guard does not keep the team alive or block cancellation.
#[must_use = "keep the guard until the worker can start"]
pub struct PendingStart {
    hold: Option<resident::StartHold>,
    changed: watch::Sender<()>,
}

impl Drop for PendingStart {
    fn drop(&mut self) {
        self.hold = None;
        self.changed.send_replace(());
    }
}

impl AgentTeam {
    /// Hold team-owned wakes for this address and mark the member pending.
    /// By default the member starts immediately. Drop the latest guard to resume.
    pub fn mark_pending(&self, name: &str) -> Result<PendingStart, Error> {
        let shared = &self.0.shared;
        let hold = shared.state().core.mark_pending(name)?;
        shared.changed.send_replace(());
        Ok(PendingStart {
            hold: Some(hold),
            changed: shared.changed.clone(),
        })
    }

    /// Notify a member of user input. Its current wait ends as interrupted.
    /// This neither injects text nor cancels workers, and never interrupts a later wait.
    pub fn notify_steer(&self, name: &str) -> Result<(), Error> {
        let shared = &self.0.shared;
        shared.state().core.notify_steer(name)?;
        shared.changed.send_replace(());
        Ok(())
    }
}

type Started<'a> = (MutexGuard<'a, crate::Session>, resident::Activity);

impl Shared {
    pub(super) async fn admission<'a>(&self, slot: u32, port: &'a Port) -> Result<Started<'a>, Error> {
        let task = self.state().core.scheduled(slot)?;
        tokio::select! {
            biased;
            _ = self.stop.cancelled() => {},
            _ = task.stop.cancelled() => {},
            () = self.timer(task.deadline) => {},
            start = self.take_port(slot, port) => return start,
        }
        self.state().core.interrupted(slot);
        self.publish();
        Err(Error::Team(super::super::TeamError::Detached))
    }

    async fn take_port<'a>(&self, slot: u32, port: &'a Port) -> Result<Started<'a>, Error> {
        let mut changed = self.changed.subscribe();
        loop {
            let guard = port.lock().await;
            let next = self.state().core.admission(slot, true)?;
            match next {
                resident::Admission::Start(action) => return Ok((guard, action)),
                resident::Admission::Covered => return Err(Error::Team(super::super::TeamError::Detached)),
                resident::Admission::Pending => {
                    drop(guard);
                    let _ = changed.changed().await;
                }
            }
        }
    }
}
