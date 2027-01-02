//! Portable policies for OpenAI-compatible Chat Completions.

use core::cmp::Ordering;

pub mod think;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum ChatFinish {
    #[default]
    Pending = 0,
    Other = 1,
    Length = 2,
    ToolCalls = 3,
    ContentFilter = 4,
    Stop = 5,
}

#[derive(Default)]
pub struct ChatStreamPolicy {
    choice: Option<f64>,
    next_index: f64,
    finish: ChatFinish,
}

impl ChatStreamPolicy {
    pub fn follow_choice(&mut self, index: f64) -> bool {
        let choice = self.choice.get_or_insert(index);
        *choice == index && self.finish == ChatFinish::Pending
    }

    pub fn next_block(&mut self) -> f64 {
        let index = self.next_index;
        self.next_index += 1.0;
        index
    }

    pub fn finish(&mut self, reason: &str) {
        self.finish = match reason {
            "stop" => ChatFinish::Stop,
            "length" => ChatFinish::Length,
            "tool_calls" | "function_call" => ChatFinish::ToolCalls,
            "content_filter" => ChatFinish::ContentFilter,
            _ => ChatFinish::Other,
        };
    }

    #[must_use]
    pub fn finish_kind(&self) -> ChatFinish {
        self.finish
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum MessageFlush {
    #[default]
    Continue = 0,
    Assistant = 1,
    UserText = 2,
    UserParts = 3,
    Discard = 4,
}

#[derive(Default)]
struct Group {
    text: bool,
    image: bool,
    calls: bool,
}

impl Group {
    fn flush(&mut self, assistant: bool) -> MessageFlush {
        let Self { text, image, calls } = core::mem::take(self);
        match (assistant, text, image, calls) {
            (_, false, false, false) => MessageFlush::Continue,
            (true, _, _, _) => MessageFlush::Assistant,
            (false, _, true, _) => MessageFlush::UserParts,
            (false, true, false, _) => MessageFlush::UserText,
            (false, false, false, true) => MessageFlush::Discard,
        }
    }
}

/// One action per input block followed by a final flush.
/// Input kinds denote ignored content, text, image, call, and result (0–4).
#[must_use]
pub fn message_plan(kinds: &[u8], assistant: bool) -> Vec<u8> {
    let mut group = Group::default();
    let mut actions = Vec::with_capacity(kinds.len().saturating_add(1));
    for &kind in kinds {
        let mut action = MessageFlush::Continue;
        match kind {
            1 => group.text = true,
            2 => group.image = true,
            3 => group.calls = true,
            4 => action = group.flush(assistant),
            _ => {}
        }
        actions.push(action as u8);
    }
    actions.push(group.flush(assistant) as u8);
    actions
}

/// Stable wire-index order. Indexes come from JSON numbers, which can overflow
/// to infinities. Callers with a NaN index use their JavaScript comparator.
#[must_use]
pub fn tool_order(indexes: &[f64]) -> Vec<u32> {
    if indexes.iter().any(|index| index.is_nan()) {
        return Vec::new();
    }
    let mut entries: Vec<_> = indexes.iter().copied().enumerate().collect();
    entries.sort_by(|(_, left), (_, right)| left.partial_cmp(right).unwrap_or(Ordering::Equal));
    entries
        .into_iter()
        .filter_map(|(position, _)| u32::try_from(position).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{ChatFinish, ChatStreamPolicy, message_plan, tool_order};

    #[test]
    fn follows_first_choice_and_preserves_terminal_signal() {
        let mut stream = ChatStreamPolicy::default();
        assert!(stream.follow_choice(4.0));
        assert!(!stream.follow_choice(0.0));
        assert_eq!(stream.next_block(), 0.0);
        assert_eq!(stream.next_block(), 1.0);
        stream.finish("function_call");
        assert_eq!(stream.finish_kind(), ChatFinish::ToolCalls);
        assert!(!stream.follow_choice(4.0));
    }

    #[test]
    fn separates_tool_results_and_distinguishes_empty_groups_from_discarded_calls() {
        let kinds = [0, 4, 1, 3, 4, 3, 4, 2];
        assert_eq!(message_plan(&kinds, true), [0, 0, 0, 0, 1, 0, 1, 0, 1]);
        assert_eq!(message_plan(&kinds, false), [0, 0, 0, 0, 2, 0, 4, 0, 3]);
    }

    #[test]
    fn keeps_stable_order_for_equal_wire_indexes_and_sorts_infinities() {
        assert_eq!(
            tool_order(&[f64::INFINITY, 0.0, -0.0, f64::NEG_INFINITY, 2.0]),
            [3, 1, 2, 4, 0]
        );
        assert!(tool_order(&[f64::NAN]).is_empty());
    }
}

mod binding;
mod errors;
mod input;
mod request;
mod translate;

pub use crate::model::WireError;
pub use binding::{
    BindingTranslator, operation_json, project_js_object, serialize_body, serialize_js_body, serialize_json,
};
pub use errors::{
    ParsedError, error_code, http_error, is_content_filtered, parse_body, request_id, retry_after, stream_error,
    transport_error,
};
pub use request::{SlotPlan, serialize};
pub use translate::{Completion, StreamOptions, Translation, Translator, json_answer_from_reasoning};

use super::codec::{js_string_with, js_trim as trim_js, put, stringify_with, utf16};
use crate::model::ModelErrorCode;
use serde_json::{Value, json};

pub fn stringify(value: &Value) -> String {
    stringify_with(value, true, wire_number)
}

fn wire_number(number: &serde_json::Number) -> String {
    number.as_f64().map_or_else(|| number.to_string(), number_text)
}

pub const PROTOCOL_ID: &str = super::protocol_constants::OPENAI_CHAT_COMPLETIONS;

/// Default relative path for OpenAI Chat Completions.
pub const ENDPOINT_PATH: &str = "/chat/completions";

pub fn default_dialect() -> Value {
    json!({
        "sampling": true,
        "maxTokensField": "max_tokens",
        "structuredOutputs": "json-schema",
        "tools": true,
        "parallelToolCalls": false,
        "streamUsage": true,
        "systemRole": "system",
        "stop": true,
        "seed": false,
        "reasoningFormat": false,
        "reasoningReplay": "auto",
        "path": ENDPOINT_PATH
    })
}

pub fn endpoint_path(dialect: &Value) -> Option<&Value> {
    dialect.get("path")
}

fn invalid(message: impl Into<String>) -> WireError {
    WireError::new(ModelErrorCode::InvalidRequest, message)
}

fn parse_wire<T: serde::de::DeserializeOwned>(json: &str) -> serde_json::Result<T> {
    serde_json::from_str(&utf16::encode(json))
}

fn nonempty(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty())
}

fn enabled(value: &Value, key: &str) -> bool {
    match value.get(key) {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        _ => true,
    }
}

fn join_text(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        js_string(value)
    }
}

fn js_string(value: &Value) -> String {
    js_string_with(value, |number| number_text(number_value(number)))
}

fn number_value(number: &serde_json::Number) -> f64 {
    number
        .as_f64()
        .or_else(|| number.to_string().parse().ok())
        .unwrap_or(f64::NAN)
}

fn number_text(number: f64) -> String {
    ryu_js::Buffer::new().format(number).to_owned()
}

impl Completion {
    /// Materialize the final chunks for JSON hosts, preserving unavailable input counts as null.
    pub fn into_chunks(self) -> Vec<Value> {
        let mut chunks = self.chunks;
        if self.nan_input_tokens {
            for usage in chunks.iter_mut().filter_map(|chunk| {
                (chunk.get("type").and_then(Value::as_str) == Some("usage"))
                    .then(|| chunk.get_mut("usage"))
                    .flatten()
                    .and_then(Value::as_object_mut)
            }) {
                usage.insert("inputTokens".into(), Value::Null);
            }
        }
        chunks
    }
}
