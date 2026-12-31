//! A value that a tool callback threw. The host keeps the value. The engine
//! decides whether the model reads it as a failed result or the run ends.
use super::{FailureDiagnostic, Fault, ToolOutcome, ToolResult, failure_span::HostFailure, protocol::ToolFailure};
use serde::{Deserialize, Serialize};

use crate::tool::errors::ToolErrorDisposition as Disposition;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Thrown {
    pub(super) error: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) diagnostic: Option<FailureDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<ToolFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disposition: Option<Disposition>,
}

impl Thrown {
    /// A typed backend supplied an error instead of returning a tool result.
    pub(super) fn execution(failure: ToolFailure, fatal: bool) -> Self {
        Self {
            error: 0,
            diagnostic: Some(FailureDiagnostic::of_tool(failure.clone())),
            failure: Some(failure),
            disposition: fatal.then_some(Disposition::Fatal),
        }
    }
    pub(super) fn fatal_tool(code: String, message: String) -> Self {
        let mut thrown = Self::execution(
            ToolFailure {
                code,
                message,
                extra: None,
            },
            true,
        );
        if let Some(error) = &mut thrown.diagnostic {
            error.fatal_tool = true;
        }
        thrown
    }

    /// An error that the host reported by its address alone. It ends the run.
    pub(super) fn retained(error: u32, diagnostic: Option<FailureDiagnostic>) -> Self {
        Self {
            error,
            diagnostic,
            failure: None,
            disposition: Some(Disposition::Fatal),
        }
    }

    /// The model of a run can answer any failure that is not fatal.
    pub(super) fn is_fatal(&self) -> bool {
        self.disposition == Some(Disposition::Fatal)
    }

    /// A callback ran on for too long after an abort.
    pub(super) fn ignored_abort(&self) -> bool {
        self.failure().code == "TOOL_TEARDOWN_TIMEOUT"
    }

    /// A program keeps host details from the code that the model wrote. Only
    /// an error meant for the model becomes a child result.
    pub(super) fn answers_program(&self) -> bool {
        self.disposition == Some(Disposition::RespondToModel)
    }

    /// What the body of a tool threw. The model reads only the code of a
    /// public tool error, and such an error always states its choice.
    pub(super) fn of_body(mut self) -> Self {
        if let (None, Some(failure)) = (self.disposition, &mut self.failure) {
            failure.code = "TOOL_FAILED".into();
        }
        self
    }

    /// A program that ended on this value also ends the call that owns it. The
    /// host reports the value as the cause of a tool error.
    pub(super) fn into_fatal(self) -> Self {
        let wrapper = FailureDiagnostic::of_tool(self.failure());
        Self {
            disposition: Some(Disposition::Fatal),
            diagnostic: Some(match self.diagnostic {
                Some(cause) => wrapper.caused_by(cause),
                None => wrapper,
            }),
            ..self
        }
    }

    /// A failed answer needs a text. An error without a message gives its name.
    pub(super) fn with_text(mut self) -> Self {
        if let (Some(failure), Some(diagnostic)) = (&mut self.failure, &self.diagnostic)
            && failure.message.is_empty()
        {
            failure.message.clone_from(&diagnostic.name);
        }
        self
    }

    pub(super) fn failure(&self) -> ToolFailure {
        self.failure
            .clone()
            .or_else(|| self.diagnostic.as_ref().map(FailureDiagnostic::tool_failure))
            .unwrap_or_else(|| ToolFailure {
                extra: Default::default(),
                code: "TOOL_FAILED".into(),
                message: "the tool failed without a message".into(),
            })
    }

    /// The failed result that takes the place of the interrupted call.
    pub(super) fn outcome(&self) -> ToolOutcome {
        ToolOutcome {
            admitted: true,
            error: Some(self.failure()),
            ..ToolOutcome::default()
        }
    }

    pub(super) fn result(&self, legacy_errors: bool) -> Result<ToolResult, Fault> {
        self.outcome().project(legacy_errors)
    }

    /// The end of the run. The result of the call is already published.
    pub(super) fn ends_run(self, call_id: Option<&str>) -> HostFailure {
        HostFailure {
            error: self.error,
            diagnostic: self.diagnostic,
            tool: call_id.map(Into::into),
        }
    }
}

/// The result of a call that stopped because an earlier call ended the run.
pub(super) fn cancelled() -> ToolOutcome {
    failed("TOOL_ABORTED", "the call was cancelled".into())
}

/// The result of a call that the run itself lets fail after it started.
pub(super) fn failed(code: &str, message: String) -> ToolOutcome {
    ToolOutcome {
        admitted: true,
        error: Some(ToolFailure {
            extra: Default::default(),
            code: code.into(),
            message,
        }),
        ..ToolOutcome::default()
    }
}
