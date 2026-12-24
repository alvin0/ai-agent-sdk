//! Apply a validated model, tool, or abort receipt to an active run.
use super::{AbortStep, Active, JsonSession, Resume, Stamp, decode, model_call::model_call, publication};
use crate::run_engine::{
    CallEnd, Completion, Fault, ModelFailure, Reason, Step, event_queue::Delivery, failure_span::HostFailure,
    report::OperationTally, wire::WireFault,
};

impl JsonSession {
    pub fn resume(&mut self, input: &str) -> Result<String, WireFault> {
        self.resume_stream(input, false)
    }

    pub fn resume_stream(&mut self, input: &str, waiting: bool) -> Result<String, WireFault> {
        let input = decode::resume(input, self.expected())?;
        self.accept_resume(input, waiting)
    }

    pub(super) fn accept_resume(&mut self, input: Resume, waiting: bool) -> Result<String, WireFault> {
        if waiting && let Some(stream) = self.active.as_ref().and_then(|active| active.stream.as_ref()) {
            stream.request_batch()?;
        }
        if self.lifecycle_pending.is_some() {
            return self.resume_lifecycle(input, |value| value.encode());
        }
        if input.observation.is_some() {
            return self.apply_observation(input, |value| value.encode());
        }
        self.resume_usage(input, |value| value.encode())
    }

    pub(super) fn apply_observation<T>(
        &mut self,
        mut input: Resume,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if let Some(replies) = input.observation.take() {
            if !input.replies.is_empty()
                || input.model_report.is_some()
                || input.accounting_stop.is_some()
                || input.model_timing.is_some()
                || input.provider_sequence.is_some()
            {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return self.resume_observation(replies, input.stamp, emit);
        }
        Err(WireFault::Run(Fault::CompletionKind))
    }

    pub(super) fn resume_run<T>(
        &mut self,
        input: Resume,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let (step, stamp) = self.resume_run_step(input)?;
        self.observed_publish(step, (stamp, false, Delivery::default()), emit)
    }

    pub(super) fn resume_run_step(&mut self, mut input: Resume) -> Result<(Step, Stamp), WireFault> {
        if self.active.as_ref().is_some_and(|active| active.maintenance_overflow) {
            self.abort_maintenance(&input.stamp.at, "public run event buffer exceeded its resource limit")?;
        }
        if input.accounting_stop.is_some() && (!self.config.external_accounting || input.model_report.is_none()) {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if input.estimated_usage.is_some()
            || input.observation.is_some()
            || active.observation.as_ref().is_some_and(|run| run.paused())
        {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let has_model_metadata = checked_model_metadata(&input)?;
        if active.runtime_memory.loading() || active.runtime_memory.saving() {
            if has_model_metadata || input.replies.len() != 1 {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            let reply = input.replies.pop().ok_or(WireFault::Run(Fault::CompletionKind))?;
            return self.memory_receipt(reply, &input.stamp).map(|step| (step, input.stamp));
        }
        if active.pending_recovery.is_some() {
            if has_model_metadata || input.replies.len() != 1 {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            let reply = input.replies.pop().ok_or(WireFault::Run(Fault::CompletionKind))?;
            return active.resume_terminal_recovery(reply).map(|step| (step, input.stamp));
        }
        if active.pending_tool_sources.is_some() {
            if has_model_metadata || input.replies.len() != 1 {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            if let (Some(clock), Some(sample)) = (&mut active.run.work_clock, input.stamp.work.take()) {
                clock.accept(sample).map_err(WireFault::Run)?;
            }
            let reply = input.replies.pop().ok_or(WireFault::Run(Fault::CompletionKind))?;
            return self
                .resume_tool_sources(reply, &input.stamp)
                .map(|step| (step, input.stamp));
        }
        self.resume_active(input)
    }

    fn resume_active(&mut self, input: Resume) -> Result<(Step, Stamp), WireFault> {
        let Resume {
            replies,
            mut stamp,
            model_report,
            accounting_stop,
            model_timing,
            provider_sequence,
            ..
        } = input;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if active.maintenance_overflow {
            active.run.validate(&replies).map_err(WireFault::Run)?;
            active.receive_observed_model(provider_sequence, model_report.as_ref())?;
            let mut step = Step::default();
            active
                .run
                .finish(&mut step, crate::run_engine::Reason::EventBufferOverflow);
            return Ok((step, stamp));
        }
        if provider_sequence.is_some()
            || active.token_budget.is_some()
            || active.run.work_clock.is_some()
            || model_report.is_some()
        {
            active.run.validate(&replies).map_err(WireFault::Run)?;
        }
        active.receive_observed_model(provider_sequence, model_report.as_ref())?;
        active.charge_tokens(model_report.as_ref());
        if let Some(stop) = accounting_stop {
            let report = model_report.as_ref().ok_or(WireFault::Run(Fault::CompletionKind))?;
            active.apply_external_accounting(stop, report)?;
        }
        if let Some(clock) = &mut active.run.work_clock {
            let sample = stamp.work.take().ok_or(WireFault::Run(Fault::CompletionKind))?;
            clock.accept(sample).map_err(WireFault::Run)?;
        }
        let model = model_report.is_some() || model_timing.is_some();
        if model && let Some(ended) = active.exceeds_caps(model_report.as_ref())? {
            return Ok((ended, stamp));
        }
        let settled_hook = active.observation.as_ref().and_then(|run| run.settled_hook(&replies));
        let transport = model_timing.as_ref().and_then(|timing| timing.transport.as_ref());
        active.run.retain_provider_accounting(model_report.as_ref(), transport);
        let mut step = active.run.resume(replies).map_err(WireFault::Run)?;
        if let Some(batch) = input.background {
            active.run.accept_background(&mut step, batch).map_err(WireFault::Run)?;
        }
        if let (Some(run), Some(status)) = (&mut active.observation, settled_hook) {
            run.finish_hook(status);
        }
        match (model_report, model_timing, &step.model) {
            (Some(report), None, Some(_)) => active.model_calls.push(report.reported()),
            (None, Some(timing), Some(end)) => active.model_calls.push(model_call(active, timing, end).reported()),
            (None, None, _) => (),
            _ => return Err(WireFault::Run(Fault::CompletionKind)),
        }
        active.run.settle_caps(&mut step);
        Ok((step, stamp))
    }

    pub fn abort(&mut self, input: &str) -> Result<String, WireFault> {
        self.accept_abort(decode(input)?)
    }

    pub(super) fn accept_abort(&mut self, receipt: AbortStep) -> Result<String, WireFault> {
        if self.lifecycle_pending.is_some() {
            return self.abort_lifecycle(receipt, |value| value.encode());
        }
        self.abort_run(receipt, |value| value.encode())
    }

    fn abort_run<T>(
        &mut self,
        input: AbortStep,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let (step, stamp) = self.abort_run_step(input)?;
        self.observed_publish(step, (stamp, false, Delivery::default()), emit)
    }

    pub(super) fn abort_run_step(&mut self, input: AbortStep) -> Result<(Step, Stamp), WireFault> {
        if let Some(failure) = input.host_failure {
            return self.fail_run_step(failure.ends_run(), input.stamp);
        }
        if input.before_model_dispatch {
            return self.abort_initial_dispatch(input);
        }
        let AbortStep {
            stamp,
            model_report,
            model_timing,
            provider_sequence,
            message,
            code,
            teardown_expired,
            sealed,
            tail,
            ..
        } = input;
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        if active.pending_usage.is_some() || active.observation.as_deref().is_some_and(super::observe::Run::paused) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        if model_report.is_some() && model_timing.is_some() {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        self.abort_maintenance(&stamp.at, message.as_deref().unwrap_or("Compaction stopped"))?;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.receive_observed_model(provider_sequence, model_report.as_ref())?;
        active.caller_abort = Some(if sealed {
            "RUNTIME_OPERATION_ABORTED".into()
        } else {
            code.unwrap_or_else(|| "OPERATION_FAILED".into())
        });
        active.sealed = sealed;
        let recovery = active.pending_recovery.take().is_some();
        if active.pending_tool_sources.take().is_some() || recovery {
            let mut step = Step::default();
            active.run.finish(&mut step, crate::run_engine::Reason::Aborted);
            return Ok((step, stamp));
        }

        let mut step = Step::default();
        let ended = active.run.read_tail(tail.unwrap_or_default(), &mut step);
        let ended = ended.map_err(WireFault::Run)?;
        let ended = if teardown_expired { CallEnd::Stuck } else { ended };
        let transport = model_timing.as_ref().and_then(|timing| timing.transport.as_ref());
        active.run.retain_provider_accounting(model_report.as_ref(), transport);
        let started = model_timing.is_some() || model_report.is_some();
        let mut step = active.run.abort_started_model(step, started).map_err(WireFault::Run)?;
        if let Some(end) = &mut step.model {
            if let Some(report) = model_report {
                active.model_calls.push(report.reported());
            } else if let Some(timing) = model_timing {
                end.call = ended;
                end.authoritative &= !teardown_expired;
                active.model_calls.push(model_call(active, timing, end).reported());
            }
            end.failure = message.map(ModelFailure::aborted);
        }
        Ok((step, stamp))
    }

    /// The host could not finish an exchange, so no reply will follow. End the
    /// run in place of the reply. The session stays usable.
    fn fail_run_step(&mut self, failure: HostFailure, stamp: Stamp) -> Result<(Step, Stamp), WireFault> {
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
            active.run.fail_host(&mut step, failure);
        }
        step.effects.clear();
        Ok((step, stamp))
    }

    /// End a run that has not published its first step.
    pub(super) fn refuse_run(&mut self, failure: ModelFailure, stamp: Stamp) -> Result<(Step, Stamp), WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.pending_tool_sources = None;
        let mut step = Step::default();
        active.run.finish(&mut step, Reason::Error { failure });
        active.run.hook_operations = OperationTally::default();
        active.run.memory_operations = OperationTally::default();
        step.events.clear();
        step.effects.clear();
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
        let step = active.run.abort_before_model_dispatch().map_err(WireFault::Run)?;
        Ok((step, input.stamp))
    }
}

fn checked_model_metadata(input: &Resume) -> Result<bool, WireFault> {
    let has_model_metadata =
        input.model_report.is_some() || input.model_timing.is_some() || input.provider_sequence.is_some();
    let finished_model = matches!(
        input.replies.as_slice(),
        [Completion::Model { eof: true, .. } | Completion::ModelClosed { .. }]
    );
    let releases_maintenance = matches!(input.replies.as_slice(), [Completion::MaintenanceComplete { .. }]);
    let failed = matches!(input.replies.as_slice(), [Completion::Failure { .. }]);
    if (input.model_report.is_some() && input.model_timing.is_some())
        || (has_model_metadata
            && !finished_model
            && !((failed || releases_maintenance) && input.model_report.is_none() && input.model_timing.is_none()))
    {
        return Err(WireFault::Run(Fault::CompletionKind));
    }
    Ok(has_model_metadata)
}

impl Active {
    fn apply_external_accounting(
        &mut self,
        stop: super::commands::AccountingStop,
        report: &crate::run_engine::report::ModelRecord,
    ) -> Result<(), WireFault> {
        use super::commands::AccountingStop;
        match stop {
            AccountingStop::Required => self.require_usage(crate::run_engine::usage_policy::Requirement::failed(None)),
            AccountingStop::Unavailable => {
                self.run.token_stop = Some(crate::run_engine::token_budget::Stop::Unavailable {
                    model_call_id: report.model_call_id.clone(),
                });
                Ok(())
            }
        }
    }
}
