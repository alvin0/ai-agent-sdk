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
        "positive" => return positive(value.as_u64(), label).map(|()| Value::Null),
        "context" => {
            return check_context(value).map(|()| Value::Null).map_err(error);
        }
        _ => {}
    }
    let text = required_text(value.as_str(), label)?;
    if kind == "name" {
        validate_member_name(text, label)?;
    }
    if let Some(limit) = input.get("limit").and_then(Value::as_f64) {
        check_size(text, label, limit, input.get("local") == Some(&Value::Bool(true)))?;
    }
    Ok(json!(text))
}

pub(crate) fn positive(value: Option<u64>, label: &str) -> Result<(), Fault> {
    if value.is_some_and(|n| (1..=9_007_199_254_740_991).contains(&n)) {
        return Ok(());
    }
    Err(error(format!("{label} must be a positive integer")))
}

pub(crate) fn description(text: &str, limit: u32) -> Result<(), Fault> {
    let label = "member description";
    required_text(Some(text), label)?;
    check_size(text, label, f64::from(limit), false)
}

fn check_size(text: &str, label: &str, limit: f64, local: bool) -> Result<(), Fault> {
    let bytes = text_size(text).1.to_string().parse::<f64>().unwrap_or(f64::INFINITY);
    if bytes > limit {
        let constraint = if local {
            format!("exceeds the {limit}-byte limit")
        } else {
            format!("must not exceed {limit} bytes")
        };
        return Err(error(format!("{label} {constraint}")));
    }
    Ok(())
}

pub(crate) fn validate_team_id(text: &str) -> Result<(), Fault> {
    use super::defaults::{ID_LABEL, ID_LIMIT};
    required_text(Some(text), ID_LABEL)?;
    check_size(text, ID_LABEL, f64::from(ID_LIMIT), false)
}

pub(super) fn required_text<'a>(value: Option<&'a str>, label: &str) -> Result<&'a str, Fault> {
    value
        .filter(|text| units(text).into_iter().any(|n| !is_js_whitespace(n)))
        .ok_or_else(|| error(format!("{label} must be a non-empty string")))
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
