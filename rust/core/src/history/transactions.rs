//! Canonical journal admission. Host effects capture detached payloads in bounded batches.
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const WINDOW: u64 = 512;

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "historyAppend" => append(input, host),
        "historyLoadSnapshot" => restore(host),
        _ => Err(Fault::new("TypeError", "Unknown history transaction")),
    }
}

fn append(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    if count == 0 {
        return Ok(Value::Null);
    }
    let max = input.get("maxEntries").and_then(Value::as_u64).unwrap_or_default();
    let length = host("length", Value::Null)?.as_u64().unwrap_or_default();
    if length.saturating_add(count) > max {
        return Err(Fault::new(
            "RangeError",
            format!("history reached its {max}-entry limit"),
        ));
    }
    let max_bytes = input.get("maxBytes").and_then(Value::as_f64).unwrap_or_default();
    host("captureRetention", Value::Null)?;
    if count == 1 {
        return single(max_bytes, host);
    }
    batch(count, max_bytes, host)
}

fn single(max: f64, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let size = number(&host("cloneOne", Value::Null)?);
    let total = number(&host("baseBytes", Value::Null)?) + size;
    if total > max {
        host("validateDetached", Value::Null)?;
        return Err(byte_limit(max));
    }
    let result = commit_one(total, host);
    if result.is_err() {
        host("rebuild", Value::Null)?;
    }
    result
}

fn commit_one(total: f64, host: &mut Effect<'_>) -> Result<Value, Fault> {
    host("validateOne", Value::Null)?;
    host("freezeOne", Value::Null)?;
    host("writeRetained", Value::Null)?;
    host("publishEntries", json!(total))?;
    host("publishRetention", Value::Null)
}

fn batch(count: u64, max: f64, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut total = number(&host("baseBytes", Value::Null)?);
    host("fork", Value::Null)?;
    let mut start = 0;
    while start < count {
        let end = count.min(start + WINDOW);
        let window = host("captureChunk", json!([start, end]))?;
        total = absorb(total, max, &window)?;
        if window.get("failed").and_then(Value::as_bool) == Some(true) {
            return host("rethrow", Value::Null);
        }
        host("finishChunk", Value::Null)?;
        start = end;
    }
    host("writeRetained", Value::Null)?;
    host("publishEntries", json!(total))?;
    host("publishIndex", Value::Null)?;
    host("publishRetention", Value::Null)
}

fn absorb(mut total: f64, max: f64, window: &Value) -> Result<f64, Fault> {
    for size in window.get("sizes").and_then(Value::as_array).into_iter().flatten() {
        total += number(size);
        if total > max {
            return Err(byte_limit(max));
        }
    }
    Ok(total)
}

fn byte_limit(max: f64) -> Fault {
    Fault::new("RangeError", format!("history reached its {max}-byte limit"))
}

fn restore(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let prune = host("prepare", Value::Null)? == true;
    host("preflight", json!(prune))?;
    host("clone", Value::Null)?;
    if prune {
        host("prune", Value::Null)?;
    }
    host("measure", Value::Null)?;
    host("validate", Value::Null)?;
    host("freeze", json!(prune))?;
    host("hydrate", Value::Null)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}
