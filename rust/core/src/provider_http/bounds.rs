//! Runtime serializer validation and native-tool response limits.
use crate::run_engine::agent::{Error, NativeTool, NativeToolName};
use serde_json::Value;

pub(crate) const MAX_DEPTH: usize = 64;
pub(crate) const MAX_NODES: usize = 200_000;
pub(crate) const MAX_ITEMS: usize = 100_000;
pub(crate) const MAX_KEY_BYTES: usize = 16_384;

/// A runtime protocol must produce a bounded JSON object synchronously.
#[derive(Clone, Copy)]
pub(crate) enum BodyFailure {
    /// The encoded request or a key exceeded its byte limit.
    Bytes,
    /// The result is not a bounded JSON object.
    Invalid,
}

impl BodyFailure {
    /// Classify a snapshot failure using the same error information available to a binding.
    pub(crate) fn snapshot(message: Option<&str>) -> Self {
        if message.is_some_and(|text| text.contains("byte bound")) {
            Self::Bytes
        } else {
            Self::Invalid
        }
    }

    /// Human-readable diagnostic and the corresponding provider error key.
    pub(crate) fn description(self) -> (&'static str, &'static str) {
        match self {
            Self::Bytes => ("runtime wire body exceeds maxRequestBytes", "WIRE_BODY_TOO_LARGE"),
            Self::Invalid => ("runtime wire body is not bounded JSON", "WIRE_BODY_INVALID"),
        }
    }

    pub(super) fn model(self) -> Error {
        let (message, key) = self.description();
        Error::model(format!("HTTP_{key}"), message)
    }
}

pub(super) fn validate(value: &Value, bytes: usize) -> Result<(), Error> {
    super::policy::objects::runtime_body(value, bytes).map_err(BodyFailure::model)
}

pub(crate) fn image_tool(name: &str) -> bool {
    name == NativeToolName::ImageGeneration.name()
}

pub(super) fn event_chars(image: bool) -> u32 {
    if image { 12 * 1_048_576 } else { 1_048_576 }
}

impl crate::http::SseLimits {
    /// Adjust a protocol default for native tools. Image generation allows 12 Mi characters
    /// per SSE event. Explicit limits set by the application take precedence.
    #[must_use]
    pub fn with_native_tools(mut self, tools: &[NativeTool]) -> Self {
        if tools.iter().any(|tool| image_tool(tool.name().name())) {
            self.max_event_chars = usize::try_from(event_chars(true)).unwrap_or(self.max_event_chars);
        }
        self
    }
}
