//! Retain the safe diagnostic alongside the host's original error capability.
use super::{Event, ToolCall, ToolResult, protocol::ToolFailure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    #[serde(rename = "type")]
    name: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

impl Diagnostic {
    pub(super) fn message(&self) -> &str {
        &self.message
    }
}

#[derive(Debug)]
pub(super) struct HostFailure {
    pub(super) error: u32,
    pub(super) diagnostic: Option<Diagnostic>,
    pub(super) tool: Option<FailedTool>,
}

#[derive(Debug)]
pub(super) enum FailedTool {
    Id(String),
    Call(ToolCall),
}

impl HostFailure {
    pub(super) fn call_id(&self) -> Option<&str> {
        match self.tool.as_ref()? {
            FailedTool::Id(id) => Some(id),
            FailedTool::Call(call) => Some(&call.call_id),
        }
    }

    fn tool_result(&self) -> Option<Event> {
        let FailedTool::Call(call) = self.tool.as_ref()? else {
            return None;
        };
        let diagnostic = self.diagnostic.as_ref()?;
        Some(Event::ToolResult {
            call: call.clone(),
            result: std::sync::Arc::new(ToolResult {
                is_error: true,
                error: Some(ToolFailure {
                    code: diagnostic.code.clone().unwrap_or_else(|| "TOOL_FAILED".into()),
                    message: diagnostic.message.clone(),
                }),
                meta: None,
                content: Vec::new(),
                value: None,
                additional_context: Vec::new(),
                concludes_turn: None,
            }),
            dispatched: None,
            declined: None,
        })
    }
}

impl super::AgentRun {
    pub(super) fn failed_tool(&self, id: &str) -> FailedTool {
        let call = match &self.phase {
            super::Phase::Tools(calls) => calls.iter().find(|call| call.call_id == id),
            super::Phase::ScheduledTools(scheduled) => scheduled.call_named(id),
            _ => None,
        };
        call.cloned()
            .map_or_else(|| FailedTool::Id(id.into()), FailedTool::Call)
    }

    pub(super) fn fail_host(&mut self, step: &mut super::Step, failure: HostFailure) {
        let error = failure.error;
        self.history_needs_pairing |= failure.tool.is_some();
        if matches!(&failure.tool, Some(FailedTool::Call(_))) {
            self.tool_operations.record(super::report::Status::Error);
        }
        if self.config.emit_events {
            step.events.extend(failure.tool_result());
        }
        step.host_failure = Some(failure);
        self.finish(step, super::Reason::HostFailure { error });
    }
}
