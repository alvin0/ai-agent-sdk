//! Synchronize pending member starts with the session port and wake deadline.
use super::{AgentTeam, Error, Shared, resident};
use tokio::sync::watch;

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

impl Shared {
    pub(super) async fn admission(
        &self,
        slot: u32,
        port: &dyn super::TeamSessionPort,
    ) -> Result<Option<resident::Activity>, Error> {
        let task = self.state().core.scheduled(slot)?;
        tokio::select! {
            biased;
            _=self.stop.cancelled()=>{},
            _=task.stop.cancelled()=>{},
            ()=self.timer(task.deadline)=>{},
            action=self.take_port(slot,port,task.stop.clone())=>return action,
        }
        Err(Error::Team(super::super::TeamError::Detached))
    }

    async fn take_port(
        &self,
        slot: u32,
        port: &dyn super::TeamSessionPort,
        signal: crate::Cancel,
    ) -> Result<Option<resident::Activity>, Error> {
        let mut changed = self.changed.subscribe();
        loop {
            if self.state().core.held(slot)? {
                let _ = changed.changed().await;
                continue;
            }
            port.when_idle(signal.clone()).await?;
            let through = self.state().core.outstanding(slot)?;
            let unanswered = port.has_unanswered_input().await?;
            let next = self.state().core.admit_port(slot, &through, unanswered)?;
            match next {
                resident::Admission::Answered => {
                    let last = port.last_outcome()?;
                    self.state().core.answered(slot, through, last)?;
                    return Ok(None);
                }
                resident::Admission::Start(action) => return Ok(Some(action)),
                resident::Admission::Covered => return Ok(None),
                resident::Admission::Pending => {
                    let _ = changed.changed().await;
                }
            }
        }
    }
}
