//! End the team. Every open worker closes before the final views are read.
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, member_id, worker_id};

impl TeamRun {
    pub(in crate::run_engine) fn begin_dispose(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.closing {
            return Ok(());
        }
        managed.timeline.release_after_idle(stamp);
        managed.closing = true;
        managed.lead_wake_pending = false;
        managed.lead_run.report_wake = false;
        for worker in managed.members.open_ids().collect::<Vec<_>>() {
            let member = member_id(worker)?;
            let (running, limit) = managed.members.observed_capacity();
            let preparing = self.setups.pending_count();
            managed.timeline.reject_spawn(
                (member, super::super::timeline::SpawnRejection::Aborted),
                (running.saturating_sub(preparing), preparing, limit),
                stamp,
            );
            self.setups.cancel(member);
            managed.members.begin_close(worker)?;
            if managed.timeline.joined(member) {
                managed.publish_detach(member, stamp)?;
                managed.timeline.detach(member);
            }
        }
        Ok(())
    }

    pub(in crate::run_engine) fn finish_dispose(&mut self, stamp: &Stamp) -> Result<(), ManagedFault> {
        if self.sessions.iter().any(|(member, session)| {
            (*member != MemberId::LEAD || session.lifecycle.is_some())
                && (session.active.is_some() || session.compaction.is_some())
        }) {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if !managed.closing {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        for worker in managed.members.open_ids().collect::<Vec<_>>() {
            let member = member_id(worker)?;
            managed.close_member(member, Some(stamp))?;
            managed.timeline.detach(member);
        }
        Ok(())
    }
}

impl Coordinator {
    pub(super) fn publish_detach(&mut self, member: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        let worker = worker_id(member)?;
        let status = self.members.status(worker).filter(|_| self.members.is_closing(worker));
        self.publish_close(member, status, Some(stamp));
        Ok(())
    }

    /// Close a worker and publish what this ends: its slot, its current run and its membership.
    /// A worker that never got a slot leaves without a trace.
    pub(super) fn close_member(&mut self, member: MemberId, stamp: Option<&Stamp>) -> Result<Status, ManagedFault> {
        let joined = self.timeline.joined(member);
        let previous = self.members.close(worker_id(member)?)?;
        self.progress_driver.activity.remove(member);
        if !joined {
            return Ok(previous);
        }
        self.publish_close(member, Some(previous), stamp);
        Ok(previous)
    }

    fn publish_close(&mut self, member: MemberId, previous: Option<Status>, stamp: Option<&Stamp>) {
        let ended = matches!(previous, Some(Status::Pending | Status::Running)).then_some((Status::Closed, false));
        if let Some(ended) = ended {
            self.timeline.worker_settled(member, ended);
        }
        if let Some(stamp) = stamp {
            if let Some(ended) = ended {
                self.timeline.observe_settlement(member, ended, stamp);
            }
            self.timeline.observe_close(member, stamp);
        }
    }
}
