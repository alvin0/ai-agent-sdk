//! Gemini Interactions request and stream codec.

const TEXT: u32 = 1;
const REASONING: u32 = 2;
const TOOL_CALL: u32 = 3;
const NONE: u32 = 0;
fn finish_reason(status: &str, saw_tool_call: bool) -> u32 {
    match status {
        "failed" => 1,
        "cancelled" => 2,
        "requires_action" => 3,
        _ if saw_tool_call => 3,
        "incomplete" | "budget_exceeded" => 4,
        _ => 0,
    }
}

#[must_use]
fn step_kind(kind: &str) -> u32 {
    match kind {
        "model_output" => TEXT,
        "thought" => REASONING,
        "function_call" => TOOL_CALL,
        _ => NONE,
    }
}

#[must_use]
fn delta_action(kind: u32, delta: &str) -> u32 {
    match (kind, delta) {
        (TEXT, "text") => 1,
        (TEXT, "text_annotation_delta") => 2,
        (REASONING, "thought_signature") => 3,
        (REASONING, "thought_summary") => 4,
        (TOOL_CALL, "arguments_delta") => 5,
        _ => 0,
    }
}

#[must_use]
fn replay_action(assistant: bool, block: &str) -> u32 {
    match block {
        "text" => 1,
        "image" => 2,
        "document" => 3,
        "reasoning" if assistant => 4,
        "tool-call" if assistant => 5,
        "tool-result" if !assistant => 6,
        _ => 0,
    }
}

mod binding;
mod request;
mod translate;

pub use super::codec::stringify;
pub use binding::{BindingTranslator, metadata_json, serialize_json};
pub(crate) use request::encoded;
pub use request::{ENDPOINT_PATH, default_dialect, serialize, serialize_body};
pub use translate::Translator;
