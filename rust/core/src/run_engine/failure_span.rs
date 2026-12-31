//! Retain the safe diagnostic alongside the host's original error capability.
use super::{Completion, Fault, ToolCall, protocol::ToolFailure, thrown::Thrown};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnostic {
    #[serde(rename = "type")]
    pub(super) name: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    /// The rest of the safe record. Only the observer reads it.
    #[serde(default, skip_serializing)]
    retryable: Option<bool>,
    #[serde(default, skip_serializing)]
    status: Option<serde_json::Number>,
    #[serde(default, skip_serializing)]
    cause_types: Option<Vec<String>>,
    /// What the error of the run says. The host sets it when the record above
    /// holds another text, for example a field of an object that is no error.
    #[serde(default, skip_serializing)]
    text: Option<String>,
    /// Preserve a typed application's explicit disposition when returning its error.
    #[serde(skip)]
    pub(super) fatal_tool: bool,
}

impl super::Reason {
    /// An error left the turn, so the turn has no outcome of its own.
    pub(super) fn is_thrown(&self) -> bool {
        match self {
            Self::HostFailure { .. } | Self::HistoryLimit { .. } => true,
            Self::Error { failure } => failure.is_thrown(),
            _ => false,
        }
    }
}

impl Diagnostic {
    pub(super) fn new(name: &str, message: String, code: Option<String>) -> Self {
        Self {
            name: name.into(),
            message,
            code,
            retryable: None,
            status: None,
            cause_types: None,
            text: None,
            fatal_tool: false,
        }
    }

    /// The error of a tool as the host reports it.
    pub(super) fn of_tool(failure: ToolFailure) -> Self {
        Self::new("ToolError", failure.message, Some(failure.code))
    }

    /// The names of the errors behind this one, nearest first.
    pub(super) fn caused_by(self, cause: Self) -> Self {
        let mut names = vec![cause.name];
        names.extend(cause.cause_types.into_iter().flatten());
        names.truncate(16);
        Self {
            cause_types: Some(names),
            ..self
        }
    }

    /// The error as an observed operation tells it.
    pub(super) fn data(&self) -> Value {
        let fields = [
            ("type", Some(json!(self.name))),
            ("message", Some(json!(self.message))),
            ("code", self.code.as_ref().map(|code| json!(code))),
            ("retryable", self.retryable.map(Value::Bool)),
            ("status", self.status.clone().map(Value::Number)),
            ("causeTypes", self.cause_types.as_ref().map(|names| json!(names))),
        ];
        fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?)))
            .collect()
    }

    /// The error as the events of the run show it.
    pub(super) fn event(&self) -> Value {
        json!(Self {
            message: self.message().to_owned(),
            ..self.clone()
        })
    }

    /// The error of a callback that the caller cut off.
    pub(super) fn aborted(code: Option<String>, cause_types: Option<Vec<String>>) -> Self {
        Self {
            cause_types,
            ..Self::new("StreamAbortError", "model stream was aborted".into(), code)
        }
    }

    /// The error of a history that takes no more entries.
    pub(super) fn full(message: &str) -> Self {
        Self::new("RangeError", message.into(), None)
    }

    /// The error of a value that the host must not send.
    pub(super) fn refused(message: &str) -> Self {
        Self::new("TypeError", message.into(), None)
    }

    /// The error of a lifecycle hook that asked to stop.
    pub(super) fn stopped(failure: &super::ModelFailure) -> Self {
        Self::new("Error", failure.message.clone(), Some(failure.code.to_string()))
    }

    pub(super) fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The text for readers outside the report, such as the lead of a team.
    pub(super) fn message(&self) -> &str {
        self.text.as_deref().unwrap_or(&self.message)
    }

    pub(super) fn tool_failure(&self) -> ToolFailure {
        ToolFailure {
            extra: Default::default(),
            code: self.code.clone().unwrap_or_else(|| "TOOL_FAILED".into()),
            message: self.message().to_owned(),
        }
    }
}

#[derive(Debug)]
pub(super) struct HostFailure {
    pub(super) error: u32,
    pub(super) diagnostic: Option<Diagnostic>,
    /// The tool call that ended the run.
    pub(super) tool: Option<String>,
}

/// What ends the run behind the results of a tool batch.
pub(super) enum BatchEnd {
    Host(HostFailure),
    /// A lifecycle hook asked for it during a call of a program.
    Stopped(String),
    /// A lifecycle hook asked for it before a call started.
    Halted(String),
}

impl HostFailure {
    pub(super) fn call_id(&self) -> Option<&str> {
        self.tool.as_deref()
    }
}

impl super::AgentRun {
    /// A reply that carries a thrown value ends the run.
    pub(super) fn end_on_failure(&mut self, step: &mut super::Step, replies: &[Completion]) -> Result<bool, Fault> {
        let Some((thrown, call, late)) = replies.iter().find_map(|reply| match reply {
            Completion::Failure {
                error,
                diagnostic,
                call_id,
                aborted,
                ..
            } => Some((Thrown::retained(*error, diagnostic.clone()), call_id, *aborted)),
            _ => None,
        }) else {
            return Ok(false);
        };
        self.record_hook(
            super::report::Status::Error,
            thrown.diagnostic.as_ref().and_then(Diagnostic::code),
        );
        self.told.aborted = late || self.told.cut_off.is_some();
        match call {
            Some(id) => self.fail_tool(step, id, thrown)?,
            None => self.end_started(step, BatchEnd::Host(thrown.ends_run(None)))?,
        }
        self.told.threw_late = self.told.cut_off.is_some();
        if let Some(outcome) = &mut step.done {
            outcome.hook_aborted = late || self.told.threw_late;
        }
        Ok(true)
    }

    fn current_call(&self, id: &str) -> Option<ToolCall> {
        match &self.phase {
            super::Phase::Tools(calls) => calls.iter().find(|call| call.call_id == id).cloned(),
            super::Phase::ScheduledTools(scheduled) => scheduled.call_named(id).cloned(),
            _ => None,
        }
    }

    /// End the run on a value that the body of one tool call threw. The model
    /// request that comes next reads the failed result like any other.
    pub(super) fn fail_tool(&mut self, step: &mut super::Step, id: &str, thrown: Thrown) -> Result<(), Fault> {
        if let Some(call) = self.current_call(id) {
            let result = thrown.result(self.config.legacy_tool_errors)?;
            self.publish_tool_result(step, call, (result, (true, false)))?;
        }
        self.end_started(step, BatchEnd::Host(thrown.ends_run(Some(id))))
    }

    pub(super) fn end_batch(&mut self, step: &mut super::Step, end: BatchEnd) {
        match end {
            BatchEnd::Host(failure) => self.fail_host(step, failure),
            BatchEnd::Stopped(message) => self.stop_from_program(step, message),
            BatchEnd::Halted(message) => self.stop_from_hook(step, message),
        }
    }

    pub(super) fn fail_host(&mut self, step: &mut super::Step, failure: HostFailure) {
        let error = failure.error;
        self.history_needs_pairing |= failure.tool.is_some();
        step.host_failure = Some(failure);
        self.finish(step, super::Reason::HostFailure { error });
    }
}
