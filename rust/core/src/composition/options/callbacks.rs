use super::{Fields, Options, absent, invalid, positive, put};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};

pub(in crate::composition) fn capture(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if absent(input) {
        return Ok(json!(0));
    }
    let mut options = Options { host };
    match input.get("context").and_then(Value::as_str) {
        Some("broker") => methods(&mut options, 1, &["request"], true),
        Some("spill") => methods(&mut options, 1, &["save", "read", "search"], true),
        Some("hooks") => methods(
            &mut options,
            1,
            &[
                "afterToolBatch",
                "beforeStep",
                "onRequestError",
                "checkpoint",
                "beforeCompletion",
                "onTerminalRecovery",
                "onTurnEnd",
            ],
            false,
        ),
        Some("interceptors") => entries(&mut options, 128, interceptor),
        Some("sections") => entries(&mut options, 64, section),
        Some("usage") => usage(&mut options),
        _ => Err(invalid("Unknown agent callback configuration")),
    }
}

fn methods(options: &mut Options<'_, '_>, parent: u64, keys: &[&str], required: bool) -> PolicyResult {
    options.host("object", json!(parent))?;
    let mut result = Fields::new();
    copy_methods(options, &mut result, parent, (keys, required))?;
    options.record(result)
}

fn copy_methods(
    options: &mut Options<'_, '_>,
    result: &mut Fields,
    parent: u64,
    (keys, required): (&[&str], bool),
) -> Result<(), Value> {
    for key in keys {
        put(result, key, method(options, parent, key, required)?);
    }
    Ok(())
}

fn method(options: &mut Options<'_, '_>, parent: u64, key: &str, required: bool) -> Result<u64, Value> {
    options.slot("method", json!([parent, key, required]))
}

fn entries(
    options: &mut Options<'_, '_>,
    limit: usize,
    capture: fn(&mut Options<'_, '_>, u64) -> PolicyResult,
) -> PolicyResult {
    let entries = options.host("array", json!([1, limit]))?;
    let entries = entries.as_array().into_iter().flatten().filter_map(Value::as_u64);
    let rows = entries
        .map(|entry| capture(options, entry))
        .collect::<Result<Vec<_>, Value>>()?;
    options.host("arrayResult", json!(rows))
}

fn interceptor(options: &mut Options<'_, '_>, entry: u64) -> PolicyResult {
    let mut fields = Fields::new();
    put(&mut fields, "name", text(options, entry, "name", 256)?);
    copy_methods(
        options,
        &mut fields,
        entry,
        (
            &["rewritesArguments", "permission", "denied", "before", "around", "after"],
            false,
        ),
    )?;
    options.record(fields)
}

fn section(options: &mut Options<'_, '_>, entry: u64) -> PolicyResult {
    let mut fields = Fields::new();
    put(&mut fields, "id", text(options, entry, "id", 256)?);
    put(&mut fields, "resolve", method(options, entry, "resolve", true)?);
    let retraction = options.read(entry, "retractionText", false)?;
    if retraction != 0 {
        validate_text(options, retraction, 4_096)?;
        put(&mut fields, "retractionText", retraction);
    }
    options.record(fields)
}

fn usage(options: &mut Options<'_, '_>) -> PolicyResult {
    let missing = options.read(1, "onMissing", false)?;
    if missing != 0 && !matches!(options.value(missing)?.as_str(), Some("warn" | "estimate" | "fail")) {
        return Err(invalid("Runtime usage policy is invalid"));
    }
    let estimator = options.read(1, "estimator", false)?;
    let timeout = options.read(1, "estimateTimeoutMs", false)?;
    if timeout != 0 && !positive(&options.value(timeout)?, 2_147_483_647.0) {
        return Err(invalid("Runtime usage estimateTimeoutMs is invalid"));
    }
    let mut result = Fields::new();
    put(&mut result, "onMissing", missing);
    put(&mut result, "estimateTimeoutMs", timeout);
    if estimator != 0 {
        let mut properties = Fields::new();
        put(&mut properties, "id", text(options, estimator, "id", 256)?);
        put(
            &mut properties,
            "estimate",
            method(options, estimator, "estimate", true)?,
        );
        put(
            &mut result,
            "estimator",
            options.slot("record", Value::Object(properties))?,
        );
    }
    options.record(result)
}

fn text(options: &mut Options<'_, '_>, parent: u64, field: &str, limit: usize) -> Result<u64, Value> {
    let slot = options.read(parent, field, true)?;
    validate_text(options, slot, limit)?;
    Ok(slot)
}

fn validate_text(options: &mut Options<'_, '_>, slot: u64, limit: usize) -> Result<(), Value> {
    if super::super::bounded_text(&options.value(slot)?, limit).is_none() {
        return Err(invalid("Invalid bounded composition text"));
    }
    Ok(())
}
