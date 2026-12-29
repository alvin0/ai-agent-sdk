use serde_json::Value;

use crate::io::bridge::PolicyResult;

pub(crate) const LEVELS: [&str; 6] = ["trace", "debug", "info", "warn", "error", "fatal"];

pub(super) fn decision(input: &Value) -> PolicyResult {
    let level = |index, value: &str| input.get(index).and_then(Value::as_str) == Some(value);
    let rank = LEVELS.iter().position(|value| level(0_usize, value));
    let threshold = LEVELS.iter().position(|value| level(1_usize, value));
    let priority = match (rank, threshold) {
        (Some(rank), Some(threshold)) if rank < threshold => Value::Null,
        (Some(0 | 1), _) => Value::from("verbose"),
        (Some(4 | 5), _) => Value::from("critical"),
        _ => Value::from("normal"),
    };
    Ok(priority)
}

/// Reject unsupported runtime logger context keys.
pub(super) fn context(keys: &Value) -> PolicyResult {
    let valid = keys
        .as_array()
        .is_some_and(|keys| keys.iter().all(|key| key == "scope" || key == "fields"));
    if !valid {
        return Err(crate::io::bridge::policy_fault(
            "TypeError",
            "Invalid runtime logger context",
        ));
    }
    Ok(Value::Null)
}

/// Check a log message in UTF-16 units before reading attached fields.
pub(super) fn message(length: &Value) -> PolicyResult {
    let [_, (_, limit), _] = super::facade_constants::RUNTIME_LOG_LIMITS;
    if !length.as_u64().is_some_and(|value| value <= u64::from(limit)) {
        return Err(crate::io::bridge::policy_fault(
            "TypeError",
            "Invalid runtime log message",
        ));
    }
    Ok(Value::Null)
}
