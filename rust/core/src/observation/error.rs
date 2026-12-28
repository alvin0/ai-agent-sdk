use crate::js_json_utf16::{text_size, truncate};
use serde_json::{Map, Value, json};

/// Shape diagnostic facts after the host has contained getters and rendered the message.
pub(crate) fn record(input: &Value) -> Value {
    let kind = input.get("kind").and_then(Value::as_str).unwrap_or_default();
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let error_type = match kind {
        "error" if name.is_empty() => "Error".into(),
        "error" => truncate(name, 128),
        "record" if record_type(name) => name.into(),
        "record" => "object".into(),
        _ => kind.into(),
    };
    let message = input.get("message").and_then(Value::as_str).unwrap_or_default();
    let mut output = Map::from_iter([("type".into(), Value::String(error_type))]);
    output.insert("message".into(), json!(truncate(message, 2_048)));
    if let Some(code) = input
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
    {
        output.insert("code".into(), json!(truncate(code, 128)));
    }
    if let Some(retryable) = input.get("retryable").filter(|retryable| retryable.is_boolean()) {
        output.insert("retryable".into(), retryable.clone());
    }
    if let Some(status) = input
        .get("status")
        .filter(|status| status.as_f64().is_some_and(|n| n.fract() == 0.0))
    {
        output.insert("status".into(), status.clone());
    }
    if let Some(causes) = input
        .get("causeTypes")
        .and_then(Value::as_array)
        .filter(|causes| !causes.is_empty())
    {
        let names: Vec<_> = causes
            .iter()
            .filter_map(Value::as_str)
            .map(|cause| truncate(cause, 128))
            .collect();
        output.insert("causeTypes".into(), json!(names));
    }
    if let Some(stack) = input.get("stack").filter(|stack| stack.is_string()) {
        output.insert("stack".into(), stack.clone());
    }
    Value::Object(output)
}

fn record_type(text: &str) -> bool {
    (1..=128).contains(&text_size(text).0)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
}
