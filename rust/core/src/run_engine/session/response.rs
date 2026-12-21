use super::{Active, ModelTiming, Stamp};
use crate::{
    model::Message,
    run_engine::{
        ModelEnd, Outcome, Reason,
        report::{
            Coverage, Delivery, DispatchState, ModelRecord, OperationCounts, RunReport, Status, UsageReport,
            usage_diagnostics,
        },
    },
};
use serde::Serialize;
use serde_json::{Map, Value, json};

#[derive(Serialize)]
pub(super) struct Response<'a> {
    text: &'a str,
    pub(super) outcome: PublicOutcome<'a>,
    pub(super) report: RunReport<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'a Message>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct PublicOutcome<'a> {
    #[serde(flatten)]
    pub(in crate::run_engine) turn: TurnOutcome<'a>,
    mode: &'static str,
    completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    completion: Option<&'a crate::run_engine::deep::Submission>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct TurnOutcome<'a> {
    #[serde(flatten)]
    pub(in crate::run_engine) facts: &'a Outcome,
    usage_report: UsageReport<'a>,
}

pub(super) fn turn_outcome<'a>(active: &'a Active, outcome: &'a Outcome) -> TurnOutcome<'a> {
    TurnOutcome {
        facts: outcome,
        usage_report: UsageReport::new(&outcome.evidence, &active.model_calls),
    }
}

#[derive(Default)]
pub(super) struct TeamReporting {
    pub(super) model_checkpoints: u64,
    delivery: Option<Delivery>,
}

pub(super) fn finalize_team_report(active: &mut Active, outcome: &Outcome) {
    let Some(team) = active.team_reporting.as_ref() else {
        return;
    };
    let model_checkpoints = team.model_checkpoints;
    // The legacy team turns these internal checkpoint and turn-end actions into
    // host hooks. The owned coordinator accounts for the same lifecycle work here.
    let tool_checkpoints = active.run.tool_operations.total();
    active
        .run
        .hook_operations
        .record_successes(model_checkpoints + tool_checkpoints + 1);
    let delivery = operation_counts(active, status(active, outcome)).detached_team_delivery();
    for call in &mut active.model_calls {
        call.delivery.clone_from(&delivery);
    }
    if let Some(team) = &mut active.team_reporting {
        team.delivery = Some(delivery);
    }
}

fn status(active: &Active, outcome: &Outcome) -> Status {
    if active.sealed {
        return Status::Unknown;
    }
    if active.runtime_memory.aborted {
        return Status::Aborted;
    }
    if active.runtime_memory.failure.is_some() {
        return Status::Error;
    }
    match outcome.reason {
        Reason::Aborted => Status::Aborted,
        Reason::HostFailure { .. }
        | Reason::Error { .. }
        | Reason::EventBufferOverflow
        | Reason::HistoryLimit { .. } => Status::Error,
        Reason::Completed
        | Reason::ConcludedByTool { .. }
        | Reason::MaxTokens
        | Reason::BudgetExhausted { .. }
        | Reason::UsageUnavailable { .. } => Status::Success,
    }
}

fn operation_counts(active: &Active, status: Status) -> OperationCounts {
    OperationCounts::report(
        status,
        &active.model_calls,
        [
            active.run.tool_operations.clone(),
            active.run.hook_operations.clone(),
            active.run.memory_operations.clone(),
            active.run.approval_operations.clone(),
            active.compaction_accounting.operations.clone(),
        ],
    )
}

fn run_diagnostics(active: &Active, usage: &UsageReport<'_>, outcome: &Outcome) -> Value {
    let mut errors = usage_diagnostics(
        &active.model_calls,
        usage,
        &outcome.reason,
        active.caller_abort.as_deref(),
    );
    if let Some(rows) = errors.as_array_mut()
        && !active.usage_errors.is_empty()
    {
        let required = crate::accounting::policy::UsageDiagnostic::Required.code();
        rows.retain(|row| row.get("code").and_then(Value::as_str) != Some(required));
        let is_primary = matches!(&outcome.reason, Reason::Error { failure } if failure.code == required);
        if is_primary {
            rows.extend(active.usage_errors.iter().cloned());
        } else {
            rows.splice(..0, active.usage_errors.iter().cloned());
        }
    }
    if let Some((rows, error)) = errors.as_array_mut().zip(active.host_error.as_ref()) {
        rows.extend(serde_json::to_value(error));
    }
    if let Some(rows) = errors.as_array_mut() {
        for diagnostic in &active.runtime_memory.diagnostics {
            let code = diagnostic.get("code").and_then(Value::as_str);
            if !rows.iter().any(|row| row.get("code").and_then(Value::as_str) == code) {
                rows.push(diagnostic.clone());
            }
        }
    }
    errors
}

pub(super) fn terminal_observation(active: &Active, outcome: &Outcome) -> (Status, Map<String, Value>) {
    let status = status(active, outcome);
    let usage = reported_usage(active, outcome);
    let errors = run_diagnostics(active, &usage, outcome);
    let data = super::observe::fields(json!({
        "completed": (outcome.yielded != Some(true) && complete(active, outcome)),
        "usage": usage,
        "operationCounts": operation_counts(active, status),
        "errorCount": errors.as_array().map_or(0, Vec::len),
    }));
    (status, data)
}

fn reported_usage<'a>(active: &'a Active, outcome: &'a Outcome) -> UsageReport<'a> {
    UsageReport::new(&outcome.evidence, &active.model_calls).include_summary(active.compaction_accounting.usage())
}

pub(super) fn response<'a>(active: &'a Active, outcome: &'a Outcome, ended: &'a Stamp) -> Response<'a> {
    let usage = UsageReport::new(&outcome.evidence, &active.model_calls);
    let summary = active.compaction_accounting.usage();
    let status = status(active, outcome);
    let operation_counts = operation_counts(active, status);
    let report = RunReport {
        kind: "run-terminal-record",
        run_id: &active.run_id,
        trace_id: &active.report_trace_id,
        started_at: &active.started.at,
        ended_at: &ended.at,
        duration_ms: (ended.monotonic_ms - active.started.monotonic_ms).max(0.0),
        status,
        usage: usage.clone().include_summary(summary),
        model_calls: &active.model_calls,
        tool_source_snapshots: &active.tool_source_snapshots,
        operation_counts,
        errors: run_diagnostics(active, &usage, outcome),
        delivery: active
            .observation
            .as_deref()
            .map(super::observe::Run::delivery)
            .unwrap_or_else(|| {
                active
                    .team_reporting
                    .as_ref()
                    .and_then(|team| team.delivery.clone())
                    .unwrap_or_else(Delivery::disabled)
            }),
    };
    Response {
        text: &outcome.text,
        outcome: PublicOutcome {
            turn: TurnOutcome {
                facts: outcome,
                usage_report: usage,
            },
            mode: active.run.config.mode.name(),
            completed: outcome.yielded != Some(true) && complete(active, outcome),
            completion: active.run.deep.as_ref().and_then(|deep| deep.completion()),
        },
        report,
        message: active.latest_assistant.as_deref(),
    }
}

impl Response<'_> {
    pub(super) fn team_terminal(&self) -> super::team_sessions::timeline::Terminal {
        super::team_sessions::timeline::Terminal::from_report(&self.report)
    }

    pub(super) fn worker_terminal(&self) -> super::managed_members::WorkerTerminal {
        let outcome = self.outcome.turn.facts;
        super::managed_members::WorkerTerminal {
            reason: outcome.reason.clone(),
            text: outcome.text.to_string(),
            completed: self.outcome.completed,
            yielded: outcome.yielded == Some(true),
            timeout_ms: None,
            structured: self.outcome.completion.map(|completion| serde_json::json!(completion)),
        }
    }
}

fn complete(active: &Active, outcome: &Outcome) -> bool {
    if active.run.pending_objective {
        return false;
    }
    if let Some(deep) = &active.run.deep {
        let eligible = matches!(
            outcome.reason,
            Reason::Completed
                | Reason::ConcludedByTool { .. }
                | Reason::BudgetExhausted {
                    forced_final_answer: true,
                    ..
                }
        );
        return eligible
            && deep.completion().is_some()
            && !crate::provider_http::policy::js_trim(&outcome.text).is_empty();
    }
    match outcome.reason {
        Reason::ConcludedByTool { .. } => true,
        Reason::Completed => {
            !crate::provider_http::policy::js_trim(&outcome.text).is_empty()
                || active
                    .latest_assistant
                    .as_deref()
                    .is_some_and(crate::run_engine::model_output::has_image)
        }
        Reason::Aborted
        | Reason::Error { .. }
        | Reason::MaxTokens
        | Reason::UsageUnavailable { .. }
        | Reason::BudgetExhausted { .. }
        | Reason::EventBufferOverflow
        | Reason::HistoryLimit { .. }
        | Reason::HostFailure { .. } => false,
    }
}

pub(super) fn model_call(active: &Active, timing: ModelTiming, end: &ModelEnd) -> ModelRecord {
    let status = match end.finish.as_str() {
        "error" => Status::Error,
        "aborted" => Status::Aborted,
        _ => Status::Success,
    };
    let duration_ms = (timing.ended.monotonic_ms - timing.started.monotonic_ms).max(0.0);
    let error = end.failure.as_ref().map(|failure| failure.report_error()).or_else(|| {
        (status == Status::Success && !end.authoritative).then(|| {
            serde_json::json!({
                "type":"Error","message":"Agent operation failed",
                "code":crate::accounting::policy::UsageDiagnostic::Missing.code(),
            })
        })
    });
    let mut record = ModelRecord {
        run_id: active.run_id.clone(),
        trace_id: active.report_trace_id.clone(),
        model_call_id: timing.model_call_id,
        span_id: timing.span_id,
        provider: active.run.config.provider.clone(),
        model: active.run.config.model.clone(),
        status,
        started_at: timing.started.at,
        ended_at: timing.ended.at,
        duration_ms,
        first_output_ms: timing.first_output_ms.map(|value| value.clamp(0.0, duration_ms)),
        finish_reason: Some(end.finish.clone()),
        dispatch_state: Some(DispatchState::Unknown),
        coverage: if end.authoritative {
            Coverage::Complete
        } else if end.usage.is_some() {
            Coverage::Partial
        } else {
            Coverage::Missing
        },
        reported: end.usage.as_deref().cloned().unwrap_or_default(),
        estimated: None,
        attempts: Vec::new(),
        possibly_billed_attempts_without_usage: u64::from(end.usage.is_none()),
        authoritative: end.authoritative,
        delivery: Delivery::disabled(),
        extra: error.into_iter().map(|error| ("error".into(), error)).collect(),
    };
    if let Some(transport) = timing.transport {
        transport.apply(&mut record, end.failure.as_ref());
    }
    record
}

pub(super) fn interrupted_model_call(
    active: &Active,
    timing: ModelTiming,
    end: &ModelEnd,
    teardown_expired: bool,
) -> ModelRecord {
    let mut record = model_call(active, timing, end);
    record.status = Status::Unknown;
    record.finish_reason = None;
    let code = if teardown_expired {
        "MODEL_TEARDOWN_TIMEOUT"
    } else {
        "OPERATION_TERMINAL_MISSING"
    };
    record.extra.insert(
        "error".into(),
        serde_json::json!({ "type": "Error", "message": "Agent operation failed", "code": code }),
    );
    record
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(super) enum TerminalFault<'a> {
    HostFailure { error: u32 },
    HistoryLimit { message: &'a str },
    EventBufferOverflow,
    InvalidContinuation,
    ProgramToolChoice { message: &'a str },
    LifecycleStopped { message: &'a str },
    AuditUnavailable,
    RuntimeAborted,
    UsageRequired,
    Memory { code: &'static str, message: &'static str },
}

impl<'a> TerminalFault<'a> {
    pub(super) fn from_reason(reason: &'a Reason) -> Option<Self> {
        match reason {
            Reason::HostFailure { error } => Some(Self::HostFailure { error: *error }),
            Reason::HistoryLimit { message } => Some(Self::HistoryLimit { message }),
            Reason::EventBufferOverflow => Some(Self::EventBufferOverflow),
            Reason::Error { failure }
                if failure.code == crate::accounting::policy::UsageDiagnostic::Required.code() =>
            {
                Some(Self::UsageRequired)
            }
            Reason::Error { failure } if failure.code == "PROGRAM_HIDDEN_CHOICE" => Some(Self::ProgramToolChoice {
                message: &failure.message,
            }),
            Reason::Error { failure } if failure.code == "INVALID_TURN_CONTINUATION" => Some(Self::InvalidContinuation),
            Reason::Error { failure } if failure.code == "LIFECYCLE_HOOK_STOP" => Some(Self::LifecycleStopped {
                message: &failure.message,
            }),
            Reason::Aborted
            | Reason::Completed
            | Reason::ConcludedByTool { .. }
            | Reason::Error { .. }
            | Reason::MaxTokens
            | Reason::UsageUnavailable { .. }
            | Reason::BudgetExhausted { .. } => None,
        }
    }
}
