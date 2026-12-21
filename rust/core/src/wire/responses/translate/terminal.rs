use super::super::{WireError, js_string, put, string, uncached_input};
use crate::model::ModelErrorCode;
use serde_json::{Map, Value, json};

pub(super) fn usage(response: &Value) -> Option<Value> {
    let usage = response.get("usage")?;
    let input = usage.get("input_tokens");
    let output = usage.get("output_tokens");
    let total = usage.get("total_tokens");
    let details = usage.get("input_tokens_details");
    let read = details.and_then(|details| details.get("cached_tokens"));
    let write = details.and_then(|details| details.get("cache_write_tokens"));
    let reasoning = usage
        .get("output_tokens_details")
        .and_then(|details| details.get("reasoning_tokens"));
    if [input, output, total, read, write, reasoning]
        .iter()
        .all(|field| field.is_none())
    {
        return None;
    }

    let mut normalized = Map::new();
    put(&mut normalized, "outputTokens", output);
    put(&mut normalized, "totalTokens", total);
    for (key, field) in [
        ("cacheReadTokens", read),
        ("cacheWriteTokens", write),
        ("reasoningTokens", reasoning),
    ] {
        put(&mut normalized, key, field.filter(|value| value.as_f64() != Some(0.0)));
    }
    if let Some(input) = input {
        normalized.insert("inputTokens".into(), disjoint_input(input, read, write));
    }
    Some(json!({ "type": "usage", "usage": normalized }))
}

fn disjoint_input(input: &Value, read: Option<&Value>, write: Option<&Value>) -> Value {
    let numeric_or_missing = |counter: Option<&Value>| counter.map_or(Some(0.0), Value::as_f64);
    match (input.as_f64(), numeric_or_missing(read), numeric_or_missing(write)) {
        (Some(input), Some(read), Some(write)) => json!(uncached_input(input, read, write)),
        _ => input.clone(),
    }
}

pub(super) fn failed_error(response: &Value, display_name: &str) -> WireError {
    let error = response.get("error").unwrap_or(&Value::Null);
    let code = error
        .get("code")
        .filter(|value| !value.is_null())
        .or_else(|| error.get("type"))
        .filter(|value| !value.is_null())
        .map(js_string);
    let mapped = match code.as_deref() {
        Some("context_length_exceeded") => ModelErrorCode::ContextWindowExceeded,
        Some("insufficient_quota") => ModelErrorCode::Quota,
        Some("invalid_prompt" | "bio_policy" | "cyber_policy" | "misalignment_policy_violation") => {
            ModelErrorCode::InvalidRequest
        }
        Some("rate_limit_exceeded") => ModelErrorCode::RateLimit,
        _ => ModelErrorCode::Server,
    };
    let message = string(error, "message").map_or_else(
        || {
            format!(
                "{display_name} reported a failed response{}",
                failure_context(response, code.as_deref())
            )
        },
        str::to_owned,
    );
    WireError::new(mapped, message)
}

fn failure_context(response: &Value, code: Option<&str>) -> String {
    let mut facts = vec![code.map_or_else(|| "no error detail".into(), |code| format!("code {code}"))];
    for (key, label, maximum, punctuation) in [("id", "response", 128, ".:-"), ("status", "status", 32, "-")] {
        if let Some(value) = string(response, key).filter(|value| safe_identifier(value, maximum, punctuation)) {
            facts.push(format!("{label} {value}"));
        }
    }
    format!(" ({})", facts.join(", "))
}

fn safe_identifier(value: &str, maximum: usize, punctuation: &str) -> bool {
    !value.is_empty()
        && value.len() <= maximum
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || punctuation.contains(c))
}
