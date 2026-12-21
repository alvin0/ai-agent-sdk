use crate::{
    io::bridge::policy::{Effect, Fault},
    tool::result,
};
use serde_json::{Value, json};

fn exceeds(input: &Value, host: &mut Effect<'_>) -> Result<bool, Fault> {
    let bytes = host("bytes", Value::Null)?.as_f64().unwrap_or_default();
    Ok(bytes > input.as_f64().unwrap_or(f64::INFINITY))
}

pub fn snapshot(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if !exceeds(input, host)? {
        host("detach", Value::Null)?;
        if !exceeds(input, host)? {
            return Ok(Value::Null);
        }
    }
    let limit = input.as_f64().unwrap_or_default();
    Ok(result::failure(
        &json!(format!("tool result exceeds the {limit}-byte retention limit")),
        &json!("INVALID_TOOL_RESULT"),
    ))
}

pub fn error_code(host: &mut Effect<'_>) -> Value {
    host("code", Value::Null)
        .ok()
        .filter(Value::is_string)
        .unwrap_or_else(|| json!("TOOL_FAILED"))
}

pub fn error_message(host: &mut Effect<'_>) -> Value {
    host("message", Value::Null).unwrap_or_else(|_| json!("tool failed with an unreadable error"))
}

pub fn teardown(input: &Value) -> Value {
    let value = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let (tool, stage, timeout) = (value("tool"), value("stage"), value("timeout"));
    json!(format!(
        "tool \"{tool}\" {stage} ignored cancellation for more than {timeout}ms; \
                   the in-process operation may still be running"
    ))
}

pub fn checkpoint(input: &Value) -> Value {
    let message = input.as_str().unwrap_or_default();
    result::failure(
        &json!(format!("history checkpoint failed: {message}")),
        &json!("CHECKPOINT_FAILED"),
    )
}
