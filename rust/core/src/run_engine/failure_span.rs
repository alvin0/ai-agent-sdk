//! Retain the safe diagnostic alongside the host's original error capability.
use super::{Fault, ToolCall, protocol::ToolFailure, thrown::Thrown};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    #[serde(rename = "type")]
    pub(super) name: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    /// What the error of the run says. The host sets it when the record above
    /// holds another text, for example a field of an object that is no error.
    #[serde(default, skip_serializing)]
    text: Option<String>,
}

impl Diagnostic {
    /// The error of a tool as the host reports it.
    pub(super) fn of_tool(failure: ToolFailure) -> Self {
        Self {
            name: "ToolError".into(),
            message: failure.message,
            code: Some(failure.code),
            text: None,
        }
    }

    /// The text for readers outside the report, such as the lead of a team.
    pub(super) fn message(&self) -> &str {
        self.text.as_deref().unwrap_or(&self.message)
    }

    pub(super) fn tool_failure(&self) -> ToolFailure {
        ToolFailure {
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

impl HostFailure {
    pub(super) fn call_id(&self) -> Option<&str> {
        self.tool.as_deref()
    }
}

impl super::AgentRun {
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
        self.fail_host(step, thrown.ends_run(Some(id)));
        Ok(())
    }

    pub(super) fn fail_host(&mut self, step: &mut super::Step, failure: HostFailure) {
        let error = failure.error;
        self.history_needs_pairing |= failure.tool.is_some();
        step.host_failure = Some(failure);
        self.finish(step, super::Reason::HostFailure { error });
    }
}
