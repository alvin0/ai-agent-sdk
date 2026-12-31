//! The record of one model call in the report of its run.
use super::{Active, ModelTiming};
use crate::{
    accounting::policy::UsageDiagnostic,
    run_engine::{
        CallEnd, ModelEnd, ModelFailure,
        report::{Coverage, Delivery, DispatchState, ModelRecord, Status, transport::Retry},
    },
};
use serde_json::{Map, Value, json};

/// What the end of a stream says about its call.
struct Verdict<'a> {
    status: Status,
    finish: Option<&'a str>,
    failure: Option<&'a ModelFailure>,
    code: Option<&'static str>,
}

impl<'a> Verdict<'a> {
    fn of(end: &'a ModelEnd) -> Self {
        let unknown = |code| Self {
            status: Status::Unknown,
            finish: None,
            failure: None,
            code: Some(code),
        };
        let status = |finish: &str| match finish {
            "error" => Status::Error,
            "aborted" => Status::Aborted,
            _ => Status::Success,
        };
        match &end.call {
            CallEnd::Finished => Self {
                status: status(&end.finish),
                finish: Some(&end.finish),
                failure: end.failure.as_ref(),
                code: None,
            },
            CallEnd::Closed {
                finish,
                failure,
                exhausted,
            } => Self {
                status: finish.as_deref().filter(|_| *exhausted).map_or(Status::Aborted, status),
                finish: finish.as_deref(),
                failure: failure.as_ref(),
                code: None,
            },
            CallEnd::Silent => unknown("OPERATION_TERMINAL_MISSING"),
            CallEnd::Stuck => unknown("MODEL_TEARDOWN_TIMEOUT"),
        }
    }

    fn error(&self, timing: &ModelTiming) -> Option<Value> {
        let Some(failure) = self.failure else {
            return self.code.map(coded);
        };
        let policy = timing.transport.as_ref().map(|transport| &transport.retry);
        Some(failure.report_error(policy.unwrap_or(&Retry::default())))
    }
}

pub(super) fn not_sent(call: &mut ModelRecord) {
    call.dispatch_state = Some(DispatchState::NotSent);
    call.coverage = Coverage::NotApplicable;
    call.finish_reason = Some("aborted".into());
    call.authoritative = true;
    call.possibly_billed_attempts_without_usage = 0;
    let error = ModelFailure::local("UNKNOWN", String::new());
    call.extra.insert("error".into(), error.report_error(&Retry::default()));
}

fn coded(code: &str) -> Value {
    json!({ "type": "Error", "message": "Agent operation failed", "code": code })
}

pub(super) fn model_call(active: &Active, timing: ModelTiming, end: &ModelEnd) -> ModelRecord {
    record(
        (&active.run_id, &active.report_trace_id),
        (&active.run.config.provider, &active.run.config.model),
        timing,
        end,
    )
}

pub(super) fn record(
    (run, trace): (&str, &str),
    (provider, model): (&str, &str),
    timing: ModelTiming,
    end: &ModelEnd,
) -> ModelRecord {
    let verdict = Verdict::of(end);
    let duration_ms = (timing.ended.monotonic_ms - timing.started.monotonic_ms).max(0.0);
    let coverage = if end.usage.is_none() {
        Coverage::Missing
    } else if end.authoritative {
        Coverage::Complete
    } else {
        Coverage::Partial
    };
    let error = verdict.error(&timing);
    let mut record = ModelRecord {
        usage_required: false,
        run_id: run.to_owned(),
        trace_id: trace.to_owned(),
        model_call_id: timing.model_call_id,
        span_id: timing.span_id,
        provider: Some(provider.to_owned()),
        model: Some(model.to_owned()),
        status: verdict.status,
        started_at: timing.started.at,
        ended_at: timing.ended.at,
        duration_ms,
        first_output_ms: timing.first_output_ms.map(|value| value.clamp(0.0, duration_ms)),
        finish_reason: verdict.finish.map(str::to_owned),
        dispatch_state: Some(DispatchState::Unknown),
        coverage,
        reported: end.usage.as_deref().cloned().unwrap_or_default(),
        estimated: None,
        attempts: Vec::new(),
        possibly_billed_attempts_without_usage: u64::from(coverage != Coverage::Complete),
        authoritative: end.authoritative,
        delivery: Delivery::disabled(),
        extra: Map::from_iter(error.map(|error| ("error".into(), error))),
    };
    if let Some(transport) = timing.transport {
        let clock = (timing.started.monotonic_ms, timing.ended.monotonic_ms);
        transport.apply(&mut record, clock, end);
    }
    let missing = (record.coverage == Coverage::Missing).then_some(UsageDiagnostic::Missing.code());
    if let Some(code) = end.usage_fault.or(missing) {
        record.extra.entry("error").or_insert_with(|| coded(code));
    }
    record
}
