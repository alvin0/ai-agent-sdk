//! Apply a validated model, tool, or abort receipt to an active run.
use super::{Active, JsonSession, Resume, Stamp, cut_off::finished, decode, model_call::model_call, publication};
use crate::run_engine::{Completion, Fault, Step, event_queue::Delivery, wire::WireFault};

impl JsonSession {
    pub fn resume(&mut self, input: &str) -> Result<String, WireFault> {
        self.resume_stream(input, false)
    }

    pub fn resume_stream(&mut self, input: &str, waiting: bool) -> Result<String, WireFault> {
        let input = decode::resume(input, self.expected())?;
        self.accept_resume(input, waiting, false)
    }

    pub(super) fn accept_resume(&mut self, input: Resume, waiting: bool, short: bool) -> Result<String, WireFault> {
        let quiet = self.active.as_ref().is_some_and(|active| active.stream.is_none());
        self.advance(input, waiting, |value, pull| {
            if short && pull {
                value.encode_pull(quiet)
            } else {
                publication::packet(value)
            }
        })
    }

    pub(super) fn advance<T>(
        &mut self,
        input: Resume,
        waiting: bool,
        publish: impl Fn(publication::Publication<'_>, bool) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if input.registry_changed
            && let Some(active) = self.active.as_mut()
        {
            active.run.capture_request_catalog = true;
        }
        if waiting && let Some(stream) = self.active.as_ref().and_then(|active| active.stream.as_ref()) {
            stream.request_batch()?;
        }
        if self.admitting() {
            return self.resume_lifecycle(input, |packet| publish(packet, false));
        }
        if input.observation.is_some() {
            return self.apply_observation(input, |packet| publish(packet, false));
        }
        let input = match self.prepare_usage(input, |packet| publish(packet, false))? {
            std::ops::ControlFlow::Break(result) => return Ok(result),
            std::ops::ControlFlow::Continue(input) => input,
        };
        self.resume_run(input, |packet| publish(packet, true))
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
            return Ok((finished(active, crate::run_engine::Reason::EventBufferOverflow), stamp));
        }
        let guarded = active.run.budget.tokens.is_some() || active.run.work_clock.is_some();
        if provider_sequence.is_some() || guarded || model_report.is_some() {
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
        active
            .run
            .retain_provider_accounting(model_report.as_ref(), transport, false);
        if let Some(batch) = input.background {
            active.run.hold_background(batch);
        }
        let mut step = active.run.resume(replies).map_err(WireFault::Run)?;
        if step.cut_off_hook {
            active.report_aborted_hook(&mut step);
        }
        if let (Some(run), Some(ended)) = (&mut active.observation, settled_hook) {
            run.finish_hook(ended);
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
