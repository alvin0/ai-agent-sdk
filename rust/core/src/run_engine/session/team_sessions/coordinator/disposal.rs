//! End the team. Every open worker closes before the final views are read.
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, member_id, worker_id};

impl TeamRun {
    /// A worker can outlive a bounded close. Only the host that still owns
    /// that session may detach it when its outstanding effects finish.
    pub(in crate::run_engine::session::team_sessions) fn close_deadline(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.closing || !managed.members.drain(worker_id(member)?)? {
            return Ok(Vec::new());
        }
        managed.timeline.release_slot(member, stamp);
        let ready = managed.ready(Some(stamp))?;
        if self.retire_closed_inputs(member, stamp, true)? {
            self.publish_closed_worker_wake(member)?;
            self.tell_lead_at_once(stamp)?;
        }
        Ok(ready)
    }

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
            // An admitted run with no producer can settle immediately. A live
            // producer still owes its terminal report. Keep it attached until
            // finish_dispose observes that cancellation has settled.
            let active = self
                .sessions
                .get(&member)
                .is_some_and(|row| row.active.is_some() || row.compaction.is_some());
            if !active && managed.timeline.joined(member) {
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
        managed.publish_lead_end(stamp);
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
