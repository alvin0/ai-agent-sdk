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
