use crate::{
    io::bridge::policy::Fault,
    js_json_utf16::{text_size, units},
    js_text::is_js_whitespace,
};
use serde_json::{Value, json};

fn error(message: impl Into<String>) -> Fault {
    Fault::new("TypeError", message)
}

pub(super) fn validate(input: &Value) -> Result<Value, Fault> {
    let kind = input.get("kind").and_then(Value::as_str).unwrap_or_default();
    let label = input.get("label").and_then(Value::as_str).unwrap_or_default();
    let value = input.get("value").unwrap_or(&Value::Null);
    match kind {
        "object" if value == true => return Ok(Value::Null),
        "object" => return Err(error(format!("{label} must be an object"))),
        "positive" if value.as_u64().is_some_and(|n| (1..=9_007_199_254_740_991).contains(&n)) => {
            return Ok(Value::Null);
        }
        "positive" => return Err(error(format!("{label} must be a positive integer"))),
        "context" => {
            return check_context(value).map(|()| Value::Null).map_err(error);
        }
        _ => {}
    }
    let text = value
        .as_str()
        .filter(|text| units(text).into_iter().any(|n| !is_js_whitespace(n)))
        .ok_or_else(|| error(format!("{label} must be a non-empty string")))?;
    if kind == "name" {
        validate_member_name(text, label)?;
    }
    if let Some(limit) = input.get("limit").and_then(Value::as_f64) {
        let bytes = text_size(text).1 as f64;
        if bytes > limit {
            let wording = if input.get("local") == Some(&Value::Bool(true)) {
                "exceeds the"
            } else {
                "must not exceed"
            };
            let suffix = if wording == "exceeds the" {
                format!("{limit}-byte limit")
            } else {
                format!("{limit} bytes")
            };
            return Err(error(format!("{label} {wording} {suffix}")));
        }
    }
    Ok(json!(text))
}

pub(crate) fn validate_member_name(name: &str, label: &str) -> Result<(), Fault> {
    let mut bytes = name.bytes();
    let starts = bytes.next().is_some_and(|c| c.is_ascii_alphabetic());
    if !starts || !bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
        return Err(error(format!(
            "{label} must start with a letter and contain only letters, digits, _ or -"
        )));
    }
    if name.len() > 128 {
        return Err(error(format!("{label} must not exceed 128 characters")));
    }
    Ok(())
}

pub(crate) fn check_context(value: &Value) -> Result<(), &'static str> {
    match value.as_str() {
        Some("fresh" | "fork") => Ok(()),
        _ => Err("worker context must be 'fresh' or 'fork'"),
    }
}
