//! Results returned directly by an execution backend, before policy and history validation.
use super::{Error, ToolResult};
use crate::model::ContentBlock;
use crate::run_engine::{ToolOutcome, WireFault, protocol::ToolFailure};
use serde_json::{Map, Value};

fn remote(outcome: ToolOutcome) -> Result<ToolResult, Error> {
    outcome.project(true).map_err(WireFault::Run).map_err(Error::from)
}

impl ToolResult {
    /// A successful result with default rendering and no metadata, extra context or turn decision.
    pub fn success(value: impl serde::Serialize) -> Result<Self, Error> {
        let value = serde_json::to_value(value).map_err(|e| Error::tool(e.to_string()))?;
        remote(ToolOutcome {
            value: Some(value),
            ..ToolOutcome::default()
        })
    }

    /// A persisted failure, distinct from a backend failing to determine the outcome.
    /// The default content is the message and the caller's error renderer may replace it.
    pub fn failed(code: impl Into<String>, message: impl Into<String>) -> Result<Self, Error> {
        remote(ToolOutcome {
            error: Some(ToolFailure {
                code: code.into(),
                message: message.into(),
                extra: None,
            }),
            ..ToolOutcome::default()
        })
    }

    /// Replace the default model-facing content. The raw value remains available to policy.
    pub fn with_content(mut self, content: impl IntoIterator<Item = ContentBlock>) -> Self {
        self.content = content.into_iter().collect();
        self
    }

    /// Set UI metadata, omitted by default. It is not sent to the model.
    pub fn with_meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = Some(Value::Object(meta));
        self
    }

    /// UI metadata supplied by the backend, absent by default.
    pub fn meta(&self) -> Option<&Map<String, Value>> {
        self.meta.as_ref()?.as_object()
    }

    /// Supply additional context to append after the tool result. Empty by default.
    pub fn with_additional_context(mut self, items: impl IntoIterator<Item = ContentBlock>) -> Self {
        self.additional_context = items.into_iter().collect();
        self
    }

    /// Additional context, in insertion order.
    pub fn additional_context(&self) -> &[ContentBlock] {
        &self.additional_context
    }

    /// Let a successful tool end the turn. A failure cannot conclude the turn.
    pub fn conclude_turn(mut self) -> Result<Self, Error> {
        if self.is_error {
            return Err(Error::tool("a failed tool cannot conclude the turn"));
        }
        self.concludes_turn = Some(true);
        Ok(self)
    }

    /// Whether this response requests a terminal answer. False by default.
    pub fn concludes_turn(&self) -> bool {
        self.concludes_turn == Some(true)
    }
}
