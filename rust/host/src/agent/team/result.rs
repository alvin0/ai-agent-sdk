//! A worker handle observes the last settlement of its generation, even when
//! unread mail makes the coordinator request another model run first.
use super::{Error, Member, Report, Response};
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Clone, Default)]
pub(super) struct State {
    pub(super) result: Option<Result<Response, Error>>,
    pub(super) report: Option<Arc<Report>>,
    pub(super) delivered: Option<watch::Receiver<()>>,
}

/// A live handle. Waiting for a result does not keep the team alive.
#[derive(Clone)]
pub struct Worker {
    pub(super) warnings: Vec<String>,
    pub(super) conversation_id: Option<String>,
    pub(super) name: String,
    pub(super) member: Member,
    pub(super) team: std::sync::Weak<super::Mutex<super::Driver>>,
    pub(super) rx: watch::Receiver<State>,
}

impl Worker {
    /// File conflicts reported at admission. Empty by default.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Process unread input. No new message is sent. The reason defaults to Host.
    pub async fn wake(&self) -> Result<(), Error> {
        self.wake_for(super::TeamWakeReason::Host).await
    }

    /// Process unread input, recording the supplied reason for the next activation.
    pub async fn wake_for(&self, reason: super::TeamWakeReason) -> Result<(), Error> {
        let team = self.team.upgrade().ok_or(Error::Team(super::TeamError::Dropped))?;
        let mut owner = team.lock().await;
        owner.attached(self)?;
        let now = owner.now();
        let batch = owner.core.wake(self.member, reason, now)?;
        owner.drive(batch).await
    }

    /// The session identity at admission, retained after settlement. None for a detached reservation.
    pub fn conversation_id(&self) -> Option<&str> {
        self.conversation_id.as_deref()
    }

    /// The address used for messages and dependencies.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Send a message from the lead to this worker, optionally waking it after it finished.
    pub async fn send(&self, message: impl Into<String>, delivery: super::Delivery) -> Result<(), Error> {
        let team = self.team.upgrade().ok_or(Error::Team(super::TeamError::Dropped))?;
        let mut owner = team.lock().await;
        owner.attached(self)?;
        let now = owner.now();
        let lead = owner.address.clone();
        let batch = owner.core.send((&lead, &self.name), message.into(), (delivery, now))?;
        owner.drive(batch).await
    }

    /// Await the final result or the failure of this worker. A failure does not abort the lead.
    pub async fn result(&self) -> Result<Response, Error> {
        let mut rx = self.rx.clone();
        loop {
            let closed = rx.has_changed().is_err();
            let state = rx.borrow_and_update().clone();
            if let Some(result) = Member::read(state.result, closed)? {
                super::progress::wait(state.delivered).await;
                return result;
            }
            let _ = rx.changed().await;
        }
    }

    /// Accounting remains available on a failed or interrupted run.
    pub fn last_report(&self) -> Option<Arc<Report>> {
        self.rx.borrow().report.clone()
    }
}

pub(super) fn fail_member(batch: &mut super::resident::Batch, member: Member, error: &Error) {
    for dispatch in &mut batch.dispatches {
        if dispatch.member == member
            && let Ok(packet) = &mut dispatch.packet
            && let Some(end) = &mut packet.end
        {
            end.result = Err(error.clone());
        }
    }
}
