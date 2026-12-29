//! End an active run that an abort or a failed exchange with the host cut off.
use super::{AbortStep, Active, JsonSession, ModelTiming, Stamp, decode, model_call::model_call, publication};
use crate::run_engine::{
    BrokeOff, CallEnd, Event, FailureDiagnostic, Fault, ModelEnd, ModelFailure, Reason, SlotId, Step,
    abort_moment::{Delivered, Setup},
    event_queue::Delivery,
    failure_span::HostFailure,
    report::{ModelRecord, OperationTally, Status},
    wire::WireFault,
};

impl JsonSession {
    pub fn abort(&mut self, input: &str) -> Result<String, WireFault> {
        self.accept_abort(decode(input)?)
    }

    pub(super) fn accept_abort(&mut self, receipt: AbortStep) -> Result<String, WireFault> {
        self.interrupt(receipt, publication::packet)
    }

    pub(super) fn interrupt<T>(
        &mut self,
        receipt: AbortStep,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if self.admitting() {
            return self.abort_lifecycle(receipt, emit);
        }
        self.abort_run(receipt, emit)
    }

    fn abort_run<T>(
        &mut self,
        input: AbortStep,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let (step, stamp) = self.end_aborted_run(input)?;
        self.observed_publish(step, (stamp, false, Delivery::default()), emit)
    }

    /// The hooks hear about this end too.
    pub(super) fn end_aborted_run(&mut self, input: AbortStep) -> Result<(Step, Stamp), WireFault> {
        let (mut step, stamp) = self.abort_run_step(input)?;
        if step.done.is_some() {
            let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
            step = active.run.publish_aborted(step).map_err(WireFault::Run)?;
        }
        Ok((step, stamp))
    }

    fn check_abort(&self, two_receipts: bool) -> Result<(), WireFault> {
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        if active.pending_usage.is_some() || active.observation.as_deref().is_some_and(super::observe::Run::paused) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        if two_receipts {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        Ok(())
    }

    pub(super) fn abort_run_step(&mut self, input: AbortStep) -> Result<(Step, Stamp), WireFault> {
        if let Some(failure) = input.host_failure {
            self.mark_aborted(input.caller_aborted);
            return self.fail_run_step(failure.ends_run(), input.stamp, input.deaf_slot);
        }
        if let Some(fault) = self.deaf_child() {
            self.mark_aborted(true);
            return self.fail_run_step(fault, input.stamp, None);
        }
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let setup = active.run.setup_at(input.reaction.as_ref());
        if setup.is_none() && input.before_model_dispatch {
            return self.abort_initial_dispatch(input);
        }
        self.settle_abort(input, setup)
    }

    fn settle_abort(&mut self, input: AbortStep, setup: Option<Setup>) -> Result<(Step, Stamp), WireFault> {
        let AbortStep {
            stamp,
            model_report,
            model_timing,
            provider_sequence,
            message,
            code,
            performed,
            threw,
            teardown_expired,
            tail,
            ..
        } = input;
        self.check_abort(model_report.is_some() && model_timing.is_some())?;
        self.abort_maintenance(&stamp.at, message.as_deref().unwrap_or("Compaction stopped"))?;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.receive_observed_model(provider_sequence, model_report.as_ref())?;
        active.run.told.cut_off = Some(FailureDiagnostic::aborted(code.clone(), input.cause_types));
        active.begin_abort(code, input.sealed, threw);
        let event = input.reaction.as_ref().and_then(|entry| entry.event);
        active.stop_summary(event);
        if let Some(step) = active.interrupt_setup(setup, performed)? {
            return Ok((step, stamp));
        }
        if threw {
            active.run.forget_result_wave();
        }
        let recovery = active.pending_recovery.take().is_some();
        if active.pending_tool_sources.take().is_some() || recovery {
            return Ok((finished(active, crate::run_engine::Reason::Aborted), stamp));
        }

        let mut step = Step::default();
        active.run.cut_at(event);
        let tail = tail.unwrap_or_default().at_delivery(event, &active.run);
        let ended = active.run.read_tail(tail, &mut step);
        let ended = ended.map_err(WireFault::Run)?;
        let ended = if teardown_expired { CallEnd::Stuck } else { ended };
        let transport = model_timing.as_ref().and_then(|timing| timing.transport.as_ref());
        active
            .run
            .retain_provider_accounting(model_report.as_ref(), transport, teardown_expired);
        let started = model_timing.is_some() || model_report.is_some();
        let mut step = active
            .run
            .abort_started_model(step, (started, performed || (threw && active.run.awaiting_retry())))
            .map_err(WireFault::Run)?;
        if step.cut_off_hook {
            active.report_aborted_hook(&mut step);
        }
        if let Some(end) = &mut step.model {
            end.failure = message.map(ModelFailure::aborted);
            active.report_aborted_call(end, (model_report, model_timing), (ended, teardown_expired, !performed));
        }
        Ok((step, stamp))
    }

    fn mark_aborted(&mut self, aborted: bool) {
        if let Some(active) = &mut self.active {
            active.run.told.aborted |= aborted;
        }
    }

    /// The error of a nested call that ignored the abort. It ends the run in place of the abort.
    fn deaf_child(&self) -> Option<HostFailure> {
        let programs = self.active.as_ref()?.run.programs.as_deref()?;
        Some(programs.fatal()?.clone().ends_run(None))
    }

    /// The host could not finish an exchange, so no reply will follow. End the
    /// run in place of the reply. The session stays usable.
    fn fail_run_step(
        &mut self,
        failure: HostFailure,
        stamp: Stamp,
        deaf: Option<SlotId>,
    ) -> Result<(Step, Stamp), WireFault> {
        self.abort_maintenance(&stamp.at, "Compaction stopped")?;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.pending_usage = None;
        active.pending_tool_sources = None;
        active.pending_recovery = None;
        let mut step = Step::default();
        active.run.history_needs_pairing = true;
        if let Some(message) = active.refused.take() {
            let failure = ModelFailure::invalid_reply(message);
            active.run.finish(&mut step, Reason::Error { failure });
        } else {
            active
                .run
                .fail_callback(&mut step, failure, deaf)
                .map_err(WireFault::Run)?;
        }
        if step.done.is_none() {
            // The callbacks of the other calls still hear that the batch ends.
            return Ok((active.run.publish(step), stamp));
        }
        step.effects.clear();
        Ok((step, stamp))
    }

    /// End a run that has not published its first step. The hooks that ran before it still count.
    pub(super) fn refuse_run(
        &mut self,
        failure: ModelFailure,
        (hooks, said): (OperationTally, Vec<Event>),
        stamp: Stamp,
    ) -> Result<(Step, Stamp), WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.pending_tool_sources = None;
        let mut step = Step::default();
        active.run.finish(&mut step, Reason::Error { failure });
        active.run.opened.turn = false;
        active.run.opened.events = false;
        active.run.opened.skills = Some(Status::Success);
        if let Some(work) = &mut active.run.lifecycle {
            // No turn has failed.
            work.leave_unstarted();
        }
        active.run.tallies.hooks = hooks;
        active.run.tallies.memory = OperationTally::default();
        step.events = said;
        step.effects.clear();
        let step = active.run.publish_with_notices(step).map_err(WireFault::Run)?;
        Ok((step, stamp))
    }

    fn abort_initial_dispatch(&mut self, input: AbortStep) -> Result<(Step, Stamp), WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if input.model_report.is_some()
            || input.model_timing.is_some()
            || input.provider_sequence.is_some()
            || input.sealed
            || !active.model_calls.is_empty()
            || active.pending_usage.is_some()
            || active.observation.as_deref().is_some_and(super::observe::Run::paused)
        {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        active.run.told.cut_off = Some(FailureDiagnostic::aborted(input.code, input.cause_types));
        let mut step = active.run.abort_before_model_dispatch().map_err(WireFault::Run)?;
        if let Some(outcome) = &mut step.done {
            outcome.broke_off = active.run.told.cut_off.clone().map(BrokeOff::Thrown);
        }
        Ok((step, input.stamp))
    }
}

pub(super) fn finished(active: &mut Active, reason: crate::run_engine::Reason) -> Step {
    let mut step = Step::default();
    active.run.finish(&mut step, reason);
    step
}

impl Active {
    fn interrupt_setup(&mut self, setup: Option<Setup>, performed: bool) -> Result<Option<Step>, WireFault> {
        let mut outcome = self.run.interrupt_setup(setup, performed).map_err(WireFault::Run)?;
        if let Some(step) = outcome.as_mut().filter(|step| step.cut_off_hook) {
            self.report_aborted_hook(step);
        }
        Ok(outcome)
    }

    /// The summary span opens before emit(compaction-start) prepares its model call.
    fn stop_summary(&mut self, event: Option<Delivered>) {
        use crate::run_engine::{maintenance_rounds::Receipt, report::DispatchState};

        if !matches!(self.run.maintenance_receipt, Some(Receipt::Failed)) {
            return;
        }
        let Some(call) = self.model_calls.last_mut() else {
            return;
        };
        if call.status != Status::Aborted || !matches!(call.dispatch_state, Some(DispatchState::NotSent)) {
            return;
        }
        match event {
            Some(Delivered::SpanStart) => {
                self.model_calls.pop();
            }
            Some(Delivered::CompactionStart) => super::model_call::not_sent(call),
            _ => (),
        }
    }

    /// Keep the evidence of the model call that the abort cut off.
    fn report_aborted_call(
        &mut self,
        end: &mut ModelEnd,
        (report, timing): (Option<ModelRecord>, Option<ModelTiming>),
        (ended, teardown_expired, unsent): (CallEnd, bool, bool),
    ) {
        if let Some(report) = report {
            self.model_calls.push(report.reported());
        } else if let Some(timing) = timing {
            end.call = ended;
            end.authoritative &= !teardown_expired;
            let mut call = model_call(self, timing, end);
            if unsent {
                super::model_call::not_sent(&mut call);
            }
            self.model_calls.push(call.reported());
        }
        self.run.ledger.pass_models(self.model_calls.len());
    }
}
