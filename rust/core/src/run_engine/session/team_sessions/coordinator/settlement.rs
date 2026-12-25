//! Settle a member and publish the next admitted activation effects.
use super::super::wait_model_inputs::Retirement;
use super::{
    Fault, JsonSession, ManagedFault, MemberId, RosterFault, Stamp, TeamRun, WireFault, WorkerTerminal, worker_id,
};
use crate::{run_engine::Reason, team::settlement_queue::Report};
use std::sync::Arc;

impl super::Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn release_wait_report(
        &mut self,
        id: crate::team::settlement_queue::SettlementId,
    ) {
        self.notices.release(id);
    }

    pub(in crate::run_engine::session::team_sessions) fn enqueue_report(
        &mut self,
        order: usize,
        report: Arc<Report>,
        reserved: bool,
    ) {
        self.notices.push(order, report, reserved);
    }
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn settle(
        &mut self,
        member: MemberId,
        outcome: WorkerTerminal,
        stamp: Option<&Stamp>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        if self.managed.is_none() {
            return Ok(Vec::new());
        }
        if member == MemberId::LEAD {
            self.settle_lead(outcome, stamp)?;
        } else {
            self.settle_worker((member, outcome), (stamp, true))?;
        }
        if member != MemberId::LEAD {
            self.schedule_settlement_wake(member);
        }
        self.flush_lead_notices(stamp)?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        managed.ready(stamp)
    }

    fn schedule_settlement_wake(&mut self, member: MemberId) {
        let Some(owner) = self.managed.as_ref() else { return };
        // A join drives the last synthesis itself and returns that response.
        // Intermediate notices can wake an idle lead before the other workers finish.
        if !owner.closing
            && owner.wake_on_settlement
            && owner.lead_driven.contains(&member)
            && owner.notices.pending()
            && (!owner.lead_join.active() || owner.members.has_unsettled())
            && self
                .sessions
                .get(&MemberId::LEAD)
                .is_some_and(|lead| lead.active.is_none() && lead.compaction.is_none())
        {
            self.wake_lead = true;
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn settle_failed_setup(
        &mut self,
        member: MemberId,
        outcome: WorkerTerminal,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        self.settle_worker((member, outcome), (Some(stamp), false))?;
        self.flush_lead_notices(Some(stamp))?;
        self.managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .ready(Some(stamp))
    }

    pub(in crate::run_engine::session::team_sessions) fn flush_lead_notices(
        &mut self,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let lead = self
            .sessions
            .get_mut(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if lead.active.is_none() {
            managed.deliver_to_lead(lead, stamp)?;
        }
        Ok(())
    }

    fn settle_worker(
        &mut self,
        (member, outcome): (MemberId, WorkerTerminal),
        (stamp, publish_report): (Option<&Stamp>, bool),
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        if owner.members.is_closing(worker) {
            return Ok(());
        }
        let timed_out = outcome.timeout_ms.is_some();
        let stopped = timed_out || matches!(outcome.reason, Reason::Aborted);
        let generation = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        if owner.redirects.retiring(member, generation) {
            owner.model_inputs.settle(member, generation);
            return self.retire_input_report((member, generation), Retirement::Settled(None), stamp);
        }
        let report = owner.members.settle(worker, outcome)?;
        let status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        // The lead did not ask for this run, so it needs no report when somebody stops it.
        let dropped = owner.woken.remove(&member) && stopped;
        let report = report.filter(|_| publish_report && !dropped).map(Arc::new);
        owner.model_inputs.settle(member, generation);
        owner.model_inputs.available(member);
        owner.timeline.worker_settled(member, (status, timed_out));
        if let Some(stamp) = stamp {
            owner.timeline.observe_settlement(member, (status, timed_out), stamp);
        } else {
            owner.timeline.record();
            owner.timeline.record();
        }
        let lead = self
            .sessions
            .get_mut(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.deliver_batch_coverage(lead, member, (status, stamp))?;
        self.retire_input_report((member, generation), Retirement::Settled(report), stamp)
    }

    fn settle_lead(&mut self, outcome: WorkerTerminal, stamp: Option<&Stamp>) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(stamp) = stamp {
            owner.lead_terminal(outcome.yielded, stamp);
        }
        let has_input = self
            .sessions
            .get(&MemberId::LEAD)
            .is_some_and(JsonSession::has_unanswered_input);
        if !owner.lead_join.active() && std::mem::take(&mut owner.lead_wake_pending) && has_input {
            self.wake_lead = true;
        }
        owner.lead_join.record_outcome(&outcome);
        owner.lead_outcome_override = None;
        owner.last_lead_outcome = Some(outcome);
        Ok(())
    }
}
