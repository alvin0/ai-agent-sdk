mod deliveries;
mod fault;
use super::{Active, Stamp};
use crate::{
    model::Message,
    run_engine::{
        BrokeOff, ModelFailure, Outcome, Reason,
        report::{Delivery, OperationCounts, RunReport, Status, UsageReport, usage_diagnostics},
    },
};
pub(super) use deliveries::{TeamReporting, settle_deliveries, settle_told_end};
pub(super) use fault::TerminalFault;
use serde::Serialize;
use serde_json::{Map, Value, json};

#[derive(Serialize)]
pub(super) struct Response<'a> {
    text: &'a str,
    pub(super) outcome: PublicOutcome<'a>,
    pub(super) report: RunReport<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'a Message>,
    /// What a callback threw to end the run.
    #[serde(skip)]
    pub(super) thrown: Option<&'a crate::run_engine::FailureDiagnostic>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Answer<T, S> {
    #[serde(flatten)]
    pub(in crate::run_engine) turn: T,
    pub(super) mode: &'static str,
    pub(super) completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) completion: Option<S>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Turn<F, U> {
    #[serde(flatten)]
    pub(in crate::run_engine) facts: F,
    pub(super) usage_report: U,
}

pub(in crate::run_engine) type TurnOutcome<'a> = Turn<&'a Outcome, UsageReport<'a>>;
pub(in crate::run_engine) type PublicOutcome<'a> = Answer<TurnOutcome<'a>, &'a crate::run_engine::deep::Submission>;
pub(super) type Captured =
    Answer<Turn<Outcome, crate::run_engine::report::OwnedUsageReport>, crate::run_engine::deep::Submission>;

pub(super) type Candidate = Turn<Outcome, crate::run_engine::report::OwnedUsageReport>;

impl TurnOutcome<'_> {
    pub(super) fn candidate(&self) -> Candidate {
        Turn {
            facts: self.facts.clone(),
            usage_report: self.usage_report.to_team_report(),
        }
    }
}

impl PublicOutcome<'_> {
    pub(super) fn capture(self) -> Captured {
        Answer {
            turn: self.turn.candidate(),
            mode: self.mode,
            completed: self.completed,
            completion: self.completion.cloned(),
        }
    }
}

pub(super) fn turn_outcome<'a>(active: &'a Active, outcome: &'a Outcome) -> TurnOutcome<'a> {
    TurnOutcome {
        facts: outcome,
        usage_report: UsageReport::new(&outcome.evidence, &active.model_calls),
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
    turn_status(active, outcome)
}

/// The turn is over before the run stores its memory.
fn turn_status(active: &Active, outcome: &Outcome) -> Status {
    match outcome.reason {
        Reason::Aborted => Status::Aborted,
        Reason::HostFailure { .. } if outcome.hook_aborted => Status::Aborted,
        // The turn failed, and then the caller cut off a hook that heard of it.
        Reason::Error { .. } if active.caller_abort.is_some() => Status::Aborted,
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

fn operation_counts(active: &Active, outcome: &Outcome) -> OperationCounts {
    let turn = match outcome.reason {
        _ if active.sealed => Status::Unknown,
        // The caller cut off a hook that heard of this end.
        Reason::Error { .. } if active.caller_abort.is_some() => Status::Error,
        _ => turn_status(active, outcome),
    };
    let opened = active.run.opened;
    OperationCounts::report(
        (opened.skills, opened.turn.then_some(turn)),
        &active.model_calls,
        [
            active.run.tallies.tools.clone(),
            active.run.tallies.hooks.clone(),
            active.run.tallies.memory.clone(),
            active.run.tallies.approvals.clone(),
            active.compaction_accounting.operations.clone(),
        ],
    )
}

/// The code of an abort without one.
pub(super) const UNCODED: &str = "OPERATION_FAILED";

impl Active {
    /// A callback that the caller cut off fails with the reason of the abort.
    pub(super) fn begin_abort(&mut self, code: Option<String>, sealed: bool, threw: bool) {
        let code = if sealed {
            "RUNTIME_OPERATION_ABORTED".into()
        } else {
            code.unwrap_or_else(|| UNCODED.into())
        };
        // The question for a permission can throw too. The abort can come back once more, behind a
        // hook that heard of it.
        if threw && self.run.approval_pending && self.caller_abort.is_none() {
            self.run.ledger.fail(Some(&code));
        }
        self.caller_abort = Some(code);
        self.sealed = sealed;
    }

    pub(super) fn report_aborted_hook(&mut self, step: &mut crate::run_engine::Step) {
        let code = self.caller_abort.as_deref().filter(|code| *code != UNCODED);
        self.run.ledger.fail(code);
        if let Some(outcome) = step.done.as_mut().filter(|outcome| outcome.hook_aborted) {
            outcome.broke_off = self.run.told.cut_off.clone().map(BrokeOff::Thrown);
        }
    }
}

/// The codes of the errors that end the turn and the run, apart from a failure of the model.
fn ending_errors<'a>(active: &'a Active, outcome: &'a Outcome) -> Vec<Option<&'a str>> {
    let thrown = active
        .host_error
        .as_ref()
        .map(crate::run_engine::FailureDiagnostic::code);
    // The turn records a thrown error, and then the run does.
    // Without a turn, a failed skill lookup records it.
    let opened = active.run.opened;
    let prepared = opened.skills.is_none_or(|status| status == Status::Success);
    let rows = if opened.turn || !prepared { 2 } else { 1 };
    let thrown = thrown.into_iter().flat_map(|code| vec![code; rows]);
    // An abort inside a callback breaks off the turn like a thrown error.
    // Behind a complete turn, the host amends the report.
    let aborts = match (&outcome.broke_off, &outcome.reason) {
        (Some(_), _) => 2,
        (None, Reason::Completed) => 0,
        (None, Reason::HostFailure { .. }) if active.run.told.threw_late => 0,
        (None, _) => 1,
    };
    let aborted = active.caller_abort.as_deref().map(|code| vec![Some(code); aborts]);
    // A hook that stopped the run ends the turn too. Its error comes behind an earlier end.
    let stopped = match &outcome.broke_off {
        Some(BrokeOff::Thrown(error)) if active.caller_abort.is_none() => Some(error.code()),
        Some(BrokeOff::Ended(_)) => Some(Some(ModelFailure::HOOK_STOP)),
        _ => None,
    };
    let full = match &outcome.reason {
        Reason::HistoryLimit { .. } => true,
        Reason::Error { failure } => failure.is_thrown(),
        _ => false,
    };
    // The turn records it, and then the run does.
    let over = match &outcome.reason {
        Reason::Error { failure } if opened.turn && failure.code == ModelFailure::OVER_LEDGER => {
            Some(active.run.ledger.unmatched_tools.map_or_else(
                || vec![Some(ModelFailure::OVER_LEDGER)],
                |count| vec![Some("OPERATION_TERMINAL_MISSING"); count],
            ))
        }
        _ => None,
    };
    let full = full.then(|| vec![None; rows]);
    let thrown = thrown.chain(full.into_iter().flatten());
    let ended = stopped
        .into_iter()
        .chain(over.into_iter().flatten())
        .chain(aborted.into_iter().flatten())
        .chain(thrown);
    let open = outcome.open_tool.as_ref().map(|_| Some("OPERATION_TERMINAL_MISSING"));
    let asked = (0..active.run.tallies.approvals.open()).map(|_| Some("OPERATION_TERMINAL_MISSING"));
    ended.chain(open).chain(asked).collect()
}

fn run_diagnostics(active: &Active, usage: &UsageReport<'_>, outcome: &Outcome) -> Value {
    let reason = match &outcome.broke_off {
        Some(BrokeOff::Ended(reason)) => reason,
        _ => &outcome.reason,
    };
    let mut errors = usage_diagnostics(
        (&active.model_calls, active.run.ledger.failures()),
        usage,
        reason,
        &ending_errors(active, outcome),
    );
    if let Some(rows) = errors.as_array_mut()
        && !active.usage_errors.is_empty()
    {
        let required = crate::accounting::policy::UsageDiagnostic::Required.code();
        let is_primary = matches!(&outcome.reason, Reason::Error { failure } if failure.code == required);
        if is_primary {
            rows.splice(..0, active.usage_errors.iter().cloned());
            rows.push(json!({"code": required}));
        } else {
            rows.retain(|row| row.get("code").and_then(Value::as_str) != Some(required));
            rows.splice(..0, active.usage_errors.iter().cloned());
        }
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
    let counts = operation_counts(active, outcome);
    let data = super::observe::fields(json!({
        "completed": (outcome.yielded != Some(true) && complete(active, outcome)),
        "usage": usage,
        "operationCounts": counts,
        "errorCount": errors.as_array().map_or(0, Vec::len),
    }));
    (status, data)
}

impl Outcome {
    /// Nobody knows how a run ended while one of its calls is still open.
    pub(in crate::run_engine) fn reported(&self, status: Status) -> Status {
        if self.open_tool.is_some() {
            Status::Unknown
        } else {
            status
        }
    }
}

fn reported_usage<'a>(active: &'a Active, outcome: &'a Outcome) -> UsageReport<'a> {
    UsageReport::new(&outcome.evidence, &active.model_calls)
        .include_summary(active.compaction_accounting.usage(), outcome.evidence.idle)
}

pub(super) fn public_outcome<'a>(active: &'a Active, outcome: &'a Outcome) -> PublicOutcome<'a> {
    PublicOutcome {
        turn: turn_outcome(active, outcome),
        mode: active.run.config.mode.name(),
        completed: outcome.yielded != Some(true) && complete(active, outcome),
        completion: active.run.deep.as_ref().and_then(|deep| deep.completion()),
    }
}

pub(super) fn response<'a>(active: &'a Active, outcome: &'a Outcome, ended: &'a Stamp) -> Response<'a> {
    let usage = UsageReport::new(&outcome.evidence, &active.model_calls);
    let summary = active.compaction_accounting.usage();
    let status = status(active, outcome);
    let operation_counts = operation_counts(active, outcome);
    let report = RunReport {
        kind: "run-terminal-record",
        run_id: &active.run_id,
        trace_id: &active.report_trace_id,
        started_at: &active.started.at,
        ended_at: &ended.at,
        duration_ms: (ended.monotonic_ms - active.started.monotonic_ms).max(0.0),
        status: outcome.reported(status),
        usage: usage.clone().include_summary(summary, outcome.evidence.idle),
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
        outcome: public_outcome(active, outcome),
        report,
        message: active.latest_assistant.as_deref(),
        thrown: active.host_error.as_ref(),
    }
}

impl Response<'_> {
    pub(super) fn team_terminal(&self) -> super::team_sessions::timeline::Terminal {
        let outcome = self.outcome.turn.facts;
        super::team_sessions::timeline::Terminal::new(&self.report, (&outcome.reason, outcome.yielded == Some(true)))
    }

    /// A run that ends with an error gives no text to its team.
    pub(super) fn worker_terminal(&self, fault: Option<&TerminalFault<'_>>) -> super::managed_members::WorkerTerminal {
        let outcome = self.outcome.turn.facts;
        super::managed_members::WorkerTerminal {
            reason: outcome.reason.clone(),
            error: fault.map(|fault| fault.message(self.thrown)),
            text: fault.map_or_else(|| outcome.text.to_string(), |_| String::new()),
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
        return eligible && deep.confirmed() && !crate::provider_http::policy::js_trim(&outcome.text).is_empty();
    }
    match outcome.reason {
        Reason::ConcludedByTool { .. } => true,
        Reason::Completed => {
            !crate::provider_http::policy::js_trim(&outcome.text).is_empty()
                || active
                    .latest_assistant
                    .as_deref()
                    .is_some_and(crate::run_engine::model_output::has_image)
                    && !active.run.asked_again()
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
