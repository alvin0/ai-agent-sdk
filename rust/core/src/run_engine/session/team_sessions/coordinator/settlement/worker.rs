//! Settle a worker: a task, an answer to a message, or a run that an input replaces.
use super::super::super::{wait_model_inputs::Retirement, wait_receipts::End};
use super::super::{
    Coordinator, Fault, Generation, ManagedFault, MemberId, RosterFault, Stamp, Status, TeamRun, WireFault, WorkerId,
    WorkerTerminal, worker_id,
};
use crate::run_engine::{ModelFailure, Reason};
use std::sync::Arc;

/// The status of the worker after a run, and whether its result has an answer.
pub(super) type Settled = Option<(Status, bool)>;
type Run = (MemberId, WorkerId, Generation);

impl Coordinator {
    fn free_slot(&mut self, member: MemberId, stamp: Option<&Stamp>) {
        if let Some(stamp) = stamp {
            self.timeline.release_slot(member, stamp);
        }
    }
}

impl TeamRun {
    pub(super) fn settle_worker(
        &mut self,
        (member, outcome): (MemberId, WorkerTerminal),
        (stamp, publish_report, defer): (Option<&Stamp>, bool, bool),
    ) -> Result<Settled, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        // A start refusal is available with the spawn result itself.
        if matches!(&outcome.reason,Reason::Error{failure} if failure.code == ModelFailure::HOOK_STOP) {
            owner.lead_run.spawned.remove(&member);
        }
        let worker = worker_id(member)?;
        if owner.members.is_closing(worker) {
            return Ok(None);
        }
        let generation = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
        let run = (member, worker, generation);
        if owner.redirects.retiring(member, generation) {
            self.settle_replaced(run, outcome.text, stamp)?;
            return Ok(None);
        }
        // The lead did not ask for this run. When somebody stops it, the worker keeps its last result.
        let woken = owner.wakes.active.remove(&member);
        let stopped = outcome.timeout_ms.is_some() || matches!(outcome.reason, Reason::Aborted);
        let cancelled = woken && stopped;
        let late = owner.wakes.late.remove(&member) && !cancelled && publish_report;
        let unread = |team: &Self| {
            team.sessions
                .get(&member)
                .is_some_and(|session| session.has_unanswered_input())
        };
        if late && unread(self) {
            return self.settle_and_resume(run, (outcome, woken), stamp);
        }
        self.settle_last(run, (outcome, woken, cancelled), (stamp, publish_report, defer))
    }

    /// An input of the lead has replaced this run.
    fn settle_replaced(
        &mut self,
        (member, worker, generation): Run,
        text: String,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        owner.model_inputs.settle(member, generation);
        let report = Arc::new(owner.members.redirected_report(worker, text)?);
        // The lead reads about its interrupted task. A replaced input is no task of the lead.
        let retirement = if owner.members.at_task(worker) {
            owner.timeline.run_ended(member, (Status::Closed, false), stamp);
            owner.free_slot(member, stamp);
            Retirement::Settled(Some(report))
        } else {
            Retirement::Redirected(report)
        };
        self.retire_input_report((member, generation), retirement, stamp)
    }

    /// A message came after the last request of this run, so the worker runs again at once.
    fn settle_and_resume(
        &mut self,
        (member, worker, generation): Run,
        (outcome, woken): (WorkerTerminal, bool),
        stamp: Option<&Stamp>,
    ) -> Result<Settled, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timed_out = outcome.timeout_ms.is_some();
        let (status, usable, report) = owner.members.resume(worker, outcome)?;
        owner.timeline.run_ended(member, (status, timed_out), stamp);
        self.newly_ready.push(member);
        let remaining = owner.wake_budget(member, stamp);
        owner.members.set_input_limit(worker, remaining)?;
        self.activations
            .push(owner.answer_late_mail((member, generation), remaining));
        let report = Arc::new(report);
        let retirement = if woken {
            Retirement::Passed(report, End::Interim)
        } else {
            // The task is done. Its slot does not wait for the answer to the message.
            owner.free_slot(member, stamp);
            Retirement::Interim(report)
        };
        self.retire_input_report((member, generation), retirement, stamp)?;
        Ok(Some((status, usable)))
    }

    fn settle_last(
        &mut self,
        (member, worker, generation): Run,
        (outcome, woken, cancelled): (WorkerTerminal, bool, bool),
        (stamp, publish_report, defer): (Option<&Stamp>, bool, bool),
    ) -> Result<Settled, ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timed_out = outcome.timeout_ms.is_some();
        owner.wakes.deadlines.stop(member);
        let restored = if cancelled {
            owner.members.restore(worker)?
        } else {
            None
        };
        let kept = restored.is_some();
        let report = if let Some(restored) = restored {
            owner.carry_receipt(restored.receipts)?;
            restored.report
        } else {
            owner.members.settle(worker, outcome)?
        };
        let status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
        let report = report.filter(|_| publish_report).map(Arc::new);
        owner.model_inputs.settle(member, generation);
        owner.model_inputs.available(member);
        let ended = if kept {
            (Status::Closed, false)
        } else {
            (status, timed_out)
        };
        if publish_report {
            owner.timeline.worker_ended(member, ended, (stamp, defer));
        } else {
            owner.timeline.setup_ended(member, stamp);
        }
        let usable = status == Status::Completed && owner.batch_usable(member)?;
        let retirement = match report {
            // The run for the waiting message continues this one, and the lead reads only the last result.
            Some(report) if woken && owner.model_inputs.audit_reservations(member).0 > 0 => {
                Retirement::Passed(report, End::Settled)
            }
            report => Retirement::Settled(report),
        };
        self.retire_input_report((member, generation), retirement, stamp)?;
        Ok(Some((status, usable)))
    }
}
