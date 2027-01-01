//! Settle a member and publish the next admitted activation effects.
use super::super::timeline::{Terminal, YieldReason};
use super::{Fault, JsonSession, ManagedFault, MemberId, Stamp, TeamRun, WireFault, WorkerTerminal};
use crate::{
    run_engine::{Reason, session::host_member_outcome::Status as OutcomeStatus},
    team::settlement_queue::{Report, SettlementId},
};
use std::sync::Arc;

mod worker;

/// The last run of the lead. The roster shows only a run that the team started.
#[derive(Default)]
pub(super) struct LeadRun {
    pub(super) outcome: Option<WorkerTerminal>,
    // A fast worker must not preempt the first wait after its spawn.
    pub(super) spawned: std::collections::BTreeSet<MemberId>,
    pub(super) failure: Option<String>,
    pub(super) yielded: bool,
    /// Why the team ends the current run early.
    pub(super) yields: Option<YieldReason>,
    /// The current run has no input of the caller.
    woken: bool,
    /// The current run got a message that would have started a run of an idle lead.
    pub(super) messaged: bool,
    /// A report or a message asks for another run. Input of the host waits for the next run of the caller.
    pub(super) owed: bool,
    /// The last run that the team asked for has started, so a failure is about that run.
    pub(super) answered: bool,
    /// A report starts the next run, and the observers have not heard about it yet.
    pub(super) report_wake: bool,
    /// A call of the lead has closed a worker, and the lead has not got the waiting reports yet.
    pub(super) untold: bool,
    /// The observers have heard about the budget that ended the current run.
    pub(super) out_of_budget: bool,
    /// The end of an aborted run. The workers that it cancels end first.
    held: Option<Terminal>,
}

impl super::Coordinator {
    /// Tell the observer why a run ended before the run itself is reported.
    pub(in crate::run_engine::session::team_sessions) fn run_finished(
        &mut self,
        member: MemberId,
        terminal: Terminal,
        stamp: &Stamp,
    ) {
        let told = member == MemberId::LEAD && std::mem::take(&mut self.lead_run.out_of_budget);
        if let Some(budget) = terminal.budget.filter(|_| !told) {
            self.timeline.run_budget_exhausted(member, budget, stamp);
        }
        if member == MemberId::LEAD {
            let reason = self.lead_run.yields.take().unwrap_or(YieldReason::Host);
            if terminal.yielded {
                self.timeline.lead_yielded(reason, stamp);
            }
        }
        let shared = self.collaboration.is_some() && self.lead_join.active() && !self.lead_run.woken;
        if member == MemberId::LEAD && (shared || self.closing) && terminal.aborted() {
            self.lead_run.held = Some(terminal);
        } else {
            self.timeline.finish(member, terminal, stamp);
        }
        if self.closing && self.lead_run.held.is_some() {
            self.release_lead_end(stamp);
        }
    }

    pub(super) fn release_lead_end(&mut self, stamp: &Stamp) {
        // Disposal joins every producer, including those outside this join.
        // Publish the lead after their last bill, before the host detaches them.
        if !self.closing || !self.timeline.active_workers() {
            self.publish_lead_end(stamp);
        }
    }

    pub(super) fn publish_lead_end(&mut self, stamp: &Stamp) {
        if let Some(terminal) = self.lead_run.held.take() {
            self.timeline.finish(MemberId::LEAD, terminal, stamp);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn release_wait_report(
        &mut self,
        id: crate::team::settlement_queue::SettlementId,
    ) {
        self.notices.release(id);
    }

    /// Whoever has read a result does not get it again under its new receipt.
    fn carry_receipt(
        &mut self,
        [previous, current]: [crate::team::settlement_queue::SettlementId; 2],
    ) -> Result<(), WireFault> {
        for received in std::iter::once(&mut self.lead_received).chain(self.worker_received.values_mut()) {
            if received.contains(previous) {
                received.insert(current).map_err(WireFault::Run)?;
            }
        }
        Ok(())
    }

    /// Only the team starts a run of the lead without an input.
    pub(in crate::run_engine::session::team_sessions) fn note_start(&mut self, member: MemberId, has_input: bool) {
        if member == MemberId::LEAD {
            self.lead_run.spawned.clear();
            self.lead_run.woken = !has_input;
            self.lead_run.owed = false;
            self.lead_wake_pending = false;
        }
    }

    /// The roster shows the result of the runs that the team started. A stopped one changes nothing.
    fn record_lead_wake(&mut self, outcome: WorkerTerminal, stamp: Option<&Stamp>) {
        if matches!(outcome.reason, Reason::Aborted) {
            return;
        }
        self.show_lead_outcome(outcome);
        if let Some(stamp) = stamp {
            let status = if self.lead_run.failure.is_some() {
                OutcomeStatus::Failed
            } else {
                OutcomeStatus::Completed
            };
            self.timeline.host_outcome(MemberId::LEAD, (status, None), stamp);
        }
    }

    fn show_lead_outcome(&mut self, outcome: WorkerTerminal) {
        self.lead_run.failure = outcome.failure();
        self.lead_outcome_override = None;
        self.lead_run.outcome = Some(outcome);
    }

    pub(in crate::run_engine::session::team_sessions) fn hold_report_place(&mut self, worker: &str, order: usize) {
        self.notices.hold_place(worker, order);
    }

    pub(in crate::run_engine::session::team_sessions) fn enqueue_report(
        &mut self,
        (order, report): (usize, Arc<Report>),
        reserved: bool,
        previous: Option<SettlementId>,
    ) {
        if let Some(previous) = previous {
            self.notices.supersede(previous, (order, report), reserved);
        } else {
            self.notices.push(order, report, reserved);
        }
    }

    /// A worker whose report the last run of the lead has not read. One that the lead started comes first.
    fn unread_report(&self) -> Option<MemberId> {
        let mut senders = self.notices.senders().filter_map(|name| self.address(name)).peekable();
        let first = senders.peek().copied();
        senders.find(|sender| self.lead_driven.contains(sender)).or(first)
    }

    /// Whether the end of this worker starts a run of an idle lead. During a run of the team every
    /// worker does. Otherwise only a worker from a run of the lead does.
    pub(in crate::run_engine::session::team_sessions) fn rouses(&self, member: MemberId) -> bool {
        self.lead_join.runs() || self.lead_driven.contains(&member)
    }

    /// Whether a run of the lead opens in a moment. The host still ends the work of the last one.
    pub(super) fn wakes_lead(&self) -> bool {
        self.lead_run.owed && self.timeline.wakes_lead()
    }

    /// Whether the lead has to answer something that came after its last run.
    pub(super) fn owes_answer(&self, lead: &JsonSession) -> bool {
        self.lead_run.owed && lead.has_unanswered_input()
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
        let aborted = member == MemberId::LEAD && matches!(outcome.reason, Reason::Aborted);
        // A team wake publishes its report after the member's idle promise resolves.
        let defer = self.managed.as_ref().is_some_and(|owner| {
            owner.live_settlement()
                && owner.wakes.active.contains(&member)
                && !owner.lead_driven.contains(&member)
                && !owner.lead_join.runs()
        });
        let mut ended = None;
        if member == MemberId::LEAD {
            let returned = outcome.returned();
            self.settle_lead(outcome, stamp)?;
            let source = self.managed.as_ref().and_then(super::Coordinator::unread_report);
            if let Some(worker) = source.filter(|_| returned) {
                self.schedule_settlement_wake(worker);
            }
        } else {
            ended = self.settle_worker((member, outcome), (stamp, true, defer))?;
            self.schedule_settlement_wake(member);
        }
        // The end of the join closes the workers of an aborted run, and then the lead reads about all of them.
        if !defer && (!aborted || !self.managed.as_ref().is_some_and(|owner| owner.lead_join.active())) {
            self.flush_lead_notices(stamp)?;
        }
        self.deliver_batch_coverage(member, ended, stamp)?;
        // An input that waited for this run keeps the slot of the worker.
        let mut ready = if member == MemberId::LEAD {
            Vec::new()
        } else {
            self.activate_model_inputs(stamp)?
        };
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        // An active join wakes the lead only after the last worker.
        let wakes = !managed.lead_join.active() || (!aborted && managed.members.has_unsettled());
        if member == MemberId::LEAD && wakes && std::mem::take(&mut managed.lead_wake_pending) {
            self.wake_lead |= self
                .sessions
                .get(&member)
                .is_some_and(|session| session.has_unanswered_input());
        }
        ready.extend(managed.ready(stamp)?);
        Ok(ready)
    }

    fn schedule_settlement_wake(&mut self, member: MemberId) {
        let Some(owner) = self.managed.as_mut() else { return };
        // A join drives the last synthesis itself and returns that response.
        // Intermediate notices can wake an idle lead before the other workers finish.
        if !owner.closing
            && owner.wake_on_settlement
            && owner.rouses(member)
            && owner.notices.pending()
            && (!owner.lead_join.active() || owner.members.has_unsettled() || owner.model_inputs.queued(member))
            && self
                .sessions
                .get(&MemberId::LEAD)
                .is_some_and(|lead| lead.active.is_none() && lead.compaction.is_none())
        {
            owner.lead_run.report_wake = true;
            self.wake_lead = true;
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn settle_failed_setup(
        &mut self,
        member: MemberId,
        outcome: WorkerTerminal,
        stamp: &Stamp,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let ended = self.settle_worker((member, outcome), (Some(stamp), false, false))?;
        self.flush_lead_notices(Some(stamp))?;
        self.deliver_batch_coverage(member, ended, Some(stamp))?;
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
        if managed.closing {
            // The end of the team withdraws the reports that the lead has not read.
        } else if lead.active.is_none() {
            managed.deliver_to_lead(lead, stamp)?;
        } else {
            managed.note_settled(stamp);
        }
        Ok(())
    }

    fn settle_lead(&mut self, outcome: WorkerTerminal, stamp: Option<&Stamp>) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(stamp) = stamp {
            owner.lead_terminal(outcome.returned(), stamp);
        }
        // A run that has answered such a message counts as the run that the message would have started.
        let mut answers = std::mem::take(&mut owner.lead_run.messaged) && !matches!(outcome.reason, Reason::Aborted);
        if let Some(lead) = self.sessions.get(&MemberId::LEAD) {
            let unanswered = lead.has_unanswered_input();
            answers &= !unanswered;
            // The run has read the message that would have started another one.
            owner.lead_wake_pending &= unanswered;
        }
        if !owner.lead_wake_pending {
            owner.wakes.deadlines.stop(MemberId::LEAD);
        }
        owner.lead_run.owed = owner.lead_wake_pending;
        owner.end_meeting();
        owner.forget_door();
        owner.lead_run.yielded = outcome.yielded;
        if std::mem::take(&mut owner.lead_run.woken) {
            owner.lead_run.answered = true;
            owner.lead_join.record_outcome(&outcome);
            owner.record_lead_wake(outcome, stamp);
        } else if answers {
            owner.show_lead_outcome(outcome);
        }
        Ok(())
    }
}
