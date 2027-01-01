use super::{put, stringify, syntax, utf16};
use crate::model::{ModelErrorCode, WireError};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

pub(in crate::wire) fn tag(kind: &str) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("type".into(), json!(kind));
    result
}

pub(in crate::wire) fn copy_fields(
    target: &mut Map<String, Value>,
    source: &Map<String, Value>,
    keys: &[(&str, &str)],
) {
    for &(from, to) in keys {
        put(target, to, source.get(from));
    }
}

pub(in crate::wire) fn parse_input<T: DeserializeOwned>(data: &str, protocol: &str) -> Result<T, WireError> {
    serde_json::from_str(&utf16::encode(data))
        .map_err(|error| invalid(format!("Invalid {protocol} codec input: {error}")))
}

/// Parse JSON embedded in an already-decoded wire string.
pub(in crate::wire) fn parse_value(data: &str) -> Result<Value, String> {
    let raw = utf16::decode(data.into());
    serde_json::from_str(&utf16::encode(&raw)).map_err(|error| syntax::message(&raw, &error))
}

pub(in crate::wire) fn frame(
    data: &str,
    display_name: &str,
    parsed: serde_json::Result<Value>,
) -> Result<Value, WireError> {
    let event = parsed
        .map_err(|error| malformed_frame(display_name).with_cause("SyntaxError", syntax::message(data, &error)))?;
    if !event.is_object() {
        return Err(malformed_frame(display_name).with_cause("TypeError", "stream event must be an object"));
    }
    Ok(event)
}

pub(in crate::wire) fn malformed_frame(display_name: &str) -> WireError {
    WireError::new(
        ModelErrorCode::MalformedResponse,
        format!("{display_name} sent a malformed stream event"),
    )
}

pub(in crate::wire) fn invalid(message: impl Into<String>) -> WireError {
    WireError::new(ModelErrorCode::InvalidRequest, message)
}

pub(in crate::wire) fn encode(result: Result<Value, WireError>) -> String {
    let envelope = match result {
        Ok(value) => json!({ "value": value }),
        Err(error) => json!({ "error": error }),
    };
    stringify(&envelope)
}

#[cfg(feature = "wire-anthropic-messages")]
pub(in crate::wire) fn number(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::Bool(value) => f64::from(*value),
        Value::Null => 0.0,
        _ => {
            let text = super::js_string(value);
            let text = super::js_trim(&text);
            if text.is_empty() {
                0.0
            } else {
                text.parse().unwrap_or(f64::NAN)
            }
        }
    }
}

#[cfg(feature = "wire-gemini-interactions")]
pub(in crate::wire) fn block_end(index: &Value, block: Value) -> Value {
    let mut chunk = tag("block-end");
    put(&mut chunk, "index", Some(index));
    chunk.insert("block".into(), block);
    Value::Object(chunk)
}

/// Only primitive JSON keys can compare equal across separately parsed frames.
/// Number keys use JavaScript's number representation and normalize signed zero.
#[derive(Eq, Hash, PartialEq)]
pub(in crate::wire) enum FrameKey {
    #[cfg(feature = "wire-anthropic-messages")]
    Missing,
    Null,
    Bool(bool),
    Number(u64),
    String(String),
}

impl FrameKey {
    pub(in crate::wire) fn from_value(value: Option<&Value>) -> Option<Self> {
        Some(match value {
            #[cfg(feature = "wire-anthropic-messages")]
            None => Self::Missing,
            #[cfg(not(feature = "wire-anthropic-messages"))]
            None => return None,
            Some(Value::Null) => Self::Null,
            Some(Value::Bool(value)) => Self::Bool(*value),
            Some(Value::Number(value)) => {
                let number = value.as_f64()?;
                Self::Number(if number == 0.0 { 0 } else { number.to_bits() })
            }
            Some(Value::String(value)) => Self::String(value.clone()),
            _ => return None,
        })
    }
}
