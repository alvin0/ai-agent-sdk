//! JSON compatibility shared by the complete wire codecs.

#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(super) mod event;
mod json;
#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(super) use crate::js_json::syntax;
#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(crate) use crate::js_json_utf16 as utf16;
#[cfg(feature = "decision")]
pub(crate) use json::stringify_decision;

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(super) use json::body_envelope;
#[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
pub(super) mod replay;
#[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
pub(super) fn wire_number(envelope: bool) -> fn(&serde_json::Number) -> String {
    if envelope {
        crate::js_json::js_number
    } else {
        json::number_text
    }
}
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub use json::stringify;
#[cfg(feature = "wire-openai-chat-completions")]
pub(super) use json::stringify_with;
#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
use serde_json::{Map, Value};

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(super) fn string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(super) fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(super) fn put(map: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        map.insert(key.into(), value.clone());
    }
}

#[cfg(feature = "wire-responses")]
pub(super) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty(),
        _ => true,
    }
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub(super) fn js_string(value: &Value) -> String {
    js_string_with(value, json::number_text)
}

#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
pub(super) fn js_string_with(value: &Value, number_text: fn(&serde_json::Number) -> String) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(values) => values
            .iter()
            .map(|value| {
                if value.is_null() {
                    String::new()
                } else {
                    js_string_with(value, number_text)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
        Value::Number(number) => number_text(number),
        _ => value.to_string(),
    }
}

#[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
mod messages;
#[cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]
pub(super) use messages::*;

#[cfg(any(feature = "wire-anthropic-messages", feature = "wire-openai-chat-completions"))]
pub(in crate::wire) fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}'
        | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}
