//! Reserve closing before admitting new work, then detach cancelled addresses after teardown.
use super::super::super::TeamRun;
use super::super::{Status, meeting, worker_id};
use super::{Fault, ManagedFault, MemberId, WireFault};
use crate::run_engine::session::Stamp;

/// Why a join stops its workers.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Cause {
    /// The members had their time. The lead goes on without them.
    Timeout,
    /// The run of the lead failed.
    Failure,
    /// The caller stopped the run.
    Abort,
}

impl TeamRun {
    /// A worker without a run closes now. The others close after their runs have stopped.
    fn reserve_cancellations(&mut self, targets: &[MemberId], stamp: &Stamp) -> Result<(), ManagedFault> {
        for &target in targets {
            self.begin_close_worker(target)?;
        }
        for &target in targets {
            let worker = worker_id(target)?;
            let waits = |owner: &super::Coordinator| owner.members.status(worker) == Some(Status::Pending);
            if self.managed.as_ref().is_some_and(waits) {
                self.close_waiting(target, stamp)?;
            }
        }
        Ok(())
    }

    fn close_waiting(&mut self, target: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        // Nobody has heard about a worker that never joined the team.
        let joined = |owner: &super::Coordinator| !owner.timeline.awaits_admission(target);
        let report = self.managed.as_ref().is_some_and(joined);
        self.retire_closed_inputs(target, stamp, report)?;
        if let Some(owner) = &mut self.managed {
            owner.close_member(target, Some(stamp))?;
            owner.timeline.detach(target);
        }
        self.deliver_batch_coverage(target, Some((Status::Closed, false)), Some(stamp))?;
        self.flush_lead_notices(Some(stamp))
    }

    /// The lead reads a report about each worker that was still at work.
    fn accept_cancellations(&mut self, stamp: &Stamp) -> Result<Vec<MemberId>, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let active = owner
            .lead_join
            .active
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let running = |target| {
            self.sessions
                .get(target)
                .is_some_and(|session| session.active.is_some())
        };
        if active.cancelling.iter().any(running) {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let cancelling = std::mem::take(&mut active.cancelling);
        for &target in &cancelling {
            let worker = worker_id(target)?;
            let closed = |owner: &super::Coordinator| owner.members.status(worker) == Some(Status::Closed);
            if self.managed.as_ref().is_some_and(closed) {
                self.detach_worker(target)?;
            } else {
                self.close_worker_state(target, stamp, (true, false))?;
            }
        }
        // The answer of the join names them itself.
        self.removed.retain(|member| !cancelling.contains(member));
        Ok(cancelling)
    }

    /// Whom to stop. A caller that stops the run also gives up the workers that have finished in it.
    fn cancelled_by(&self, cause: Cause) -> Result<Vec<MemberId>, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let active = owner
            .lead_join
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let shared = owner.collaboration.is_some();
        if cause == Cause::Timeout && (!shared || active.timed_out || !active.returned) {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        let mut targets = Vec::new();
        for worker in owner.members.open_ids() {
            let member = super::member_id(worker)?;
            let stops = if shared {
                cause != Cause::Timeout || owner.pending(member)
            } else {
                active.admitted.contains(&member) && (cause == Cause::Abort || owner.pending(member))
            };
            if stops {
                targets.push(member);
            }
        }
        Ok(targets)
    }

    pub(super) fn begin_join_cancel(&mut self, stamp: &Stamp, cause: Cause) -> Result<String, ManagedFault> {
        let targets = self.reserve_join_cancel(stamp, cause)?;
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.publish_join_end((targets, None), false)
    }

    pub(super) fn reserve_join_cancel(&mut self, stamp: &Stamp, cause: Cause) -> Result<Vec<MemberId>, ManagedFault> {
        let targets = self.cancelled_by(cause)?;
        self.reserve_cancellations(&targets, stamp)?;
        if targets.is_empty() {
            self.flush_lead_notices(Some(stamp))?;
        }
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timeout = cause == Cause::Timeout;
        let returned = owner.lead_join.active.as_ref().is_some_and(|active| active.returned);
        if targets.is_empty() {
            owner.release_lead_end(stamp);
            if !timeout {
                owner.lead_join.active = None;
            }
        } else if let Some(active) = &mut owner.lead_join.active {
            active.timed_out = timeout;
            active.cancelling.clone_from(&targets);
        }
        if !timeout {
            owner.finish_progress(
                stamp,
                if returned {
                    super::Stop::Aborted
                } else {
                    super::Stop::RunEnded
                },
            );
        }
        owner.nothing_wakes();
        Ok(targets)
    }
}

impl super::Coordinator {
    /// Nothing of the stopped run wakes the lead again.
    fn nothing_wakes(&mut self) {
        self.lead_wake_pending = false;
        self.lead_run.report_wake = false;
        self.lead_run.owed = false;
    }
}

impl super::JsonTeamSessions {
    pub(super) fn finish_join_cancel(&mut self, stamp: Option<&Stamp>) -> Result<String, ManagedFault> {
        let stamp = stamp.ok_or(WireFault::Run(Fault::CompletionKind))?;
        let (ready, removed) = self.finish_cancellations(stamp)?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let output = owner.publish_join_end((ready, Some(&removed)), false)?;
        self.forget_members(&removed);
        Ok(output)
    }

    pub(super) fn finish_cancellations(
        &mut self,
        stamp: &Stamp,
    ) -> Result<(Vec<MemberId>, Vec<MemberId>), ManagedFault> {
        let removed = self.0.accept_cancellations(stamp)?;
        self.0.flush_lead_notices(Some(stamp))?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.nothing_wakes();
        if owner.lead_join.active.as_ref().is_some_and(|active| active.timed_out) {
            let lead = self
                .0
                .sessions
                .get_mut(&MemberId::LEAD)
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            owner.tell_lead(lead, meeting::EXPIRED)?;
        } else {
            owner.lead_join.active = None;
        }
        owner.release_lead_end(stamp);
        self.0.wake_lead = false;
        let mut ready = std::mem::take(&mut self.0.newly_ready);
        ready.extend(owner.ready(Some(stamp))?);
        Ok((ready, removed))
    }

    pub(super) fn forget_members(&mut self, removed: &[MemberId]) {
        for &member in removed {
            self.0.forget_cancelled(member);
        }
    }
}
