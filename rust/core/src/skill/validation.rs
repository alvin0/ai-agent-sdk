use super::definition_constants::{MAX_SKILL_ID_CHARS, MAX_SKILL_RESOURCE_PATH_CHARS};
use serde_json::Value;

use crate::io::bridge::{PolicyResult, policy_fault};

pub(super) fn dispatch(operation: &str, input: &Value) -> PolicyResult {
    let label = string(input, "label");
    match operation {
        "identity" => {
            let id = string(input, "id");
            if u64::try_from(id.len()).unwrap_or(u64::MAX) > MAX_SKILL_ID_CHARS || !id.split('-').all(identity_part) {
                return Err(policy_fault("TypeError", format!("{label} id must be kebab-case")));
            }
        }
        "text" => {
            if input.get("nonEmpty").and_then(Value::as_bool) != Some(true) {
                return Err(policy_fault("TypeError", format!("{label} must be a non-empty string")));
            }
            if let (Some(length), Some(max)) = (number(input, "length"), number(input, "max"))
                && length > max
            {
                let suffix = input.get("suffix").and_then(Value::as_str).unwrap_or("exceeds");
                return Err(policy_fault("RangeError", format!("{label} {suffix} {max} characters")));
            }
        }
        "path" => {
            let path = string(input, "path");
            let length = number(input, "length").unwrap_or(f64::INFINITY);
            if length > f64::from(u32::try_from(MAX_SKILL_RESOURCE_PATH_CHARS).unwrap_or(u32::MAX))
                || !relative_path(path)
            {
                return Err(policy_fault(
                    "TypeError",
                    format!("{label} resource '{path}' must be a normalized relative path"),
                ));
            }
        }
        "size" => {
            if !number(input, "value").is_some_and(safe_count) {
                return Err(policy_fault(
                    "TypeError",
                    format!("{label} must be a non-negative safe integer"),
                ));
            }
        }
        "invocationField" => {
            if input.get("valid").and_then(Value::as_bool) != Some(true) {
                return Err(policy_fault("TypeError", format!("{label} must be boolean")));
            }
        }
        _ => return Err(policy_fault("TypeError", "Unknown skill validation")),
    }
    Ok(Value::Null)
}

fn string<'a>(input: &'a Value, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(input: &Value, key: &str) -> Option<f64> {
    input.get(key).and_then(Value::as_f64)
}

fn safe_count(value: f64) -> bool {
    (0.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
}

fn identity_part(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn relative_path(path: &str) -> bool {
    !path.bytes().any(|byte| matches!(byte, 0..=31 | 127 | b'\\'))
        && !matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
