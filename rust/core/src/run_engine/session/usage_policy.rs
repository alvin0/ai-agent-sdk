//! Keep the model completion in Rust while the configured estimator runs.
use super::{AbortStep, Active, JsonSession, Resume, Stamp, publication::Publication};
use crate::run_engine::{
    Completion, Fault,
    event_queue::Delivery,
    report::ModelRecord,
    usage_policy::{self, Action, Estimate, Requirement},
    wire::WireFault,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ops::ControlFlow::{self, Break, Continue};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Request<'a> {
    pub(super) report: &'a ModelRecord,
    pub(super) milliseconds: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reply {
    pub(super) model_call_id: String,
    pub(super) estimate: Estimate,
}

pub(super) struct Pending {
    response: Resume,
}

impl JsonSession {
    pub(super) fn prepare_usage<T>(
        &mut self,
        mut input: Resume,
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<ControlFlow<T, Resume>, WireFault> {
        if let Some(reply) = input.estimated_usage.take() {
            if !input.replies.is_empty()
                || input.model_report.is_some()
                || input.accounting_stop.is_some()
                || input.model_timing.is_some()
                || input.observation.is_some()
                || input.provider_sequence.is_some()
            {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return self.finish_estimation(reply, input.stamp, emit);
        }
        let Some(active) = self.active.as_mut() else {
            return Err(WireFault::Run(Fault::Finished));
        };
        if active.pending_usage.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        if self.config.usage_policy.is_some() && input.model_timing.is_some() {
            input.bill(active)?;
        }
        let Some((config, report)) = self.config.usage_policy.as_ref().zip(input.model_report.as_mut()) else {
            return Ok(Continue(input));
        };
        if !matches!(
            input.replies.as_slice(),
            [Completion::Model { eof: true, .. } | Completion::ModelClosed { .. }]
        ) {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        active.run.validate(&input.replies).map_err(WireFault::Run)?;
        match config.action(report) {
            Action::Preserve => Ok(Continue(input)),
            Action::Require => {
                report.usage_required = true;
                active.require_usage(Requirement::failed(None))?;
                Ok(Continue(input))
            }
            Action::Estimate { milliseconds } => {
                active.pending_usage = Some(Box::new(Pending { response: input }));
                let report = active
                    .pending_usage
                    .as_ref()
                    .and_then(|pending| pending.response.model_report.as_ref())
                    .ok_or(WireFault::Run(Fault::CompletionKind))?;
                emit(JsonSession::estimation_wave(Request { report, milliseconds })).map(Break)
            }
        }
    }

    fn finish_estimation<T>(
        &mut self,
        reply: Reply,
        stamp: Stamp,
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<ControlFlow<T, Resume>, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let expected = active
            .pending_usage
            .as_ref()
            .and_then(|pending| pending.response.model_report.as_ref())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if expected.model_call_id != reply.model_call_id {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let Pending { mut response } = *active
            .pending_usage
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let estimate = match reply.estimate {
            Estimate::Cancelled { message, code } => {
                return self
                    .cancel_estimation(response, (message, code, stamp), emit)
                    .map(Break);
            }
            estimate => estimate,
        };
        let report = response
            .model_report
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionKind))?;
        match usage_policy::apply(report, estimate) {
            Ok(estimated) => report.estimated = Some(estimated),
            Err(fault) => {
                report.usage_required = true;
                active.require_usage(Requirement::failed(Some(fault)))?;
            }
        }
        let mut stamp = stamp;
        if let (Some(current), Some(deferred)) = (&mut stamp.work, response.stamp.work.take()) {
            current.prepend(deferred);
        }
        response.stamp = stamp;
        Ok(Continue(response))
    }

    fn cancel_estimation<T>(
        &mut self,
        response: Resume,
        (message, code, stamp): (String, Option<String>, Stamp),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        active.run.validate(&response.replies).map_err(WireFault::Run)?;
        let mut partial = crate::run_engine::Step::default();
        let mut replies = response.replies.into_iter();
        match replies.next() {
            Some(Completion::Model {
                chunks,
                sizes,
                eof: true,
                ..
            }) if replies.next().is_none() => {
                active
                    .run
                    .retain_model_batch(&mut partial, (chunks, sizes))
                    .map_err(WireFault::Run)?;
            }
            Some(Completion::ModelClosed { .. }) if replies.next().is_none() => {}
            _ => return Err(WireFault::Run(Fault::CompletionKind)),
        }
        let (mut terminal, stamp) = self.abort_run_step(AbortStep {
            stamp,
            reaction: None,
            message: Some(message),
            code,
            cause_types: None,
            model_report: response.model_report,
            model_timing: response.model_timing,
            provider_sequence: response.provider_sequence,
            teardown_expired: false,
            sealed: false,
            performed: false,
            threw: false,
            before_model_dispatch: false,
            host_failure: None,
            deaf_slot: None,
            caller_aborted: false,
            tail: None,
        })?;
        partial.events.append(&mut terminal.events);
        terminal.events = partial.events;
        self.observed_publish(terminal, (stamp, false, Delivery::default()), emit)
    }
}

impl Active {
    pub(super) fn require_usage(&mut self, requirement: Requirement) -> Result<(), WireFault> {
        let requirement: Value = serde_json::to_value(requirement).map_err(WireFault::Output)?;
        self.usage_errors.push(requirement);
        self.run.usage_required = true;
        Ok(())
    }
}
