use super::{Fields, Options, absent, invalid, positive, put};
use crate::composition::facade_constants::{CLOSE_TIMEOUT_MS, STARTUP_TIMEOUT_MS};
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

const ROOT: &[&str] = &[
    "experimentalCodeMode",
    "providers",
    "defaultProvider",
    "signal",
    "resource",
    "observability",
    "closeTimeoutMs",
    "startupTimeoutMs",
    "diagnosticMaxEvents",
    "diagnosticMaxBytes",
];
const OBSERVATION: &[&str] = &[
    "mode",
    "content",
    "minimumLogLevel",
    "exporters",
    "maxQueueEvents",
    "maxQueueBytes",
    "maxBatchEvents",
    "maxBatchBytes",
    "flushTimeoutMs",
    "shutdownTimeoutMs",
    "processors",
    "redactors",
    "includeErrorStacks",
    "openSpan",
];
const UNSUPPORTED: &str = "Runtime options contain unsupported fields";

pub(in crate::composition) fn close(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if absent(input) {
        return Ok(json!(0));
    }
    let mut port = Options { host };
    port.keys(1, &["signal"], UNSUPPORTED)?;
    let signal = port.read(1, "signal", false)?;
    port.host("capture", json!(["signal", signal, 1]))
}

pub(in crate::composition) fn owner(_: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut port = Options { host };
    port.keys(1, ROOT, UNSUPPORTED)?;
    let observation = port.read(1, "observability", false)?;
    let observation = if observation == 0 {
        port.slot("literal", json!({}))?
    } else {
        observation
    };
    let mut observed = observation_prefix(&mut port, observation)?;
    let code_mode = port.read(1, "experimentalCodeMode", false)?;
    let code_mode = port.capture("experimentalCodeMode", code_mode, 1)?;
    let default_provider = port.read(1, "defaultProvider", false)?;
    let signal = port.read(1, "signal", false)?;
    let signal = port.capture("signal", signal, 1)?;
    let resource = port.read(1, "resource", false)?;
    for key in [
        "maxQueueEvents",
        "maxQueueBytes",
        "maxBatchEvents",
        "maxBatchBytes",
        "flushTimeoutMs",
        "shutdownTimeoutMs",
    ] {
        put(&mut observed, key, timeout(&mut port, observation, key, None)?);
    }
    let observed = port.slot("record", Value::Object(observed))?;
    let providers = port.read(1, "providers", true)?;
    let mut result = Fields::new();
    for (key, slot) in [
        ("providers", providers),
        ("experimentalCodeMode", code_mode),
        ("defaultProvider", default_provider),
        ("signal", signal),
        ("resource", resource),
        ("observability", observed),
    ] {
        put(&mut result, key, slot);
    }
    for (key, default) in [
        ("closeTimeoutMs", Some(CLOSE_TIMEOUT_MS)),
        ("startupTimeoutMs", Some(STARTUP_TIMEOUT_MS)),
        ("diagnosticMaxEvents", None),
        ("diagnosticMaxBytes", None),
    ] {
        put(&mut result, key, timeout(&mut port, 1, key, default)?);
    }
    port.record(result)
}

fn observation_prefix(port: &mut Options<'_, '_>, parent: u64) -> Result<Fields, Value> {
    port.keys(parent, OBSERVATION, UNSUPPORTED)?;
    let mode = port.read(parent, "mode", false)?;
    let content = port.read(parent, "content", false)?;
    let level = port.read(parent, "minimumLogLevel", false)?;
    let stacks = port.read(parent, "includeErrorStacks", false)?;
    let value = port.value(mode)?;
    let mode = if value.is_null() {
        port.slot("literal", json!("operational"))?
    } else {
        mode
    };
    validate(
        port,
        mode,
        &["operational", "reliable", "audit"],
        "Invalid observation delivery mode",
    )?;
    validate(
        port,
        content,
        &["none", "metadata"],
        "Invalid observation content policy",
    )?;
    validate(
        port,
        level,
        &["trace", "debug", "info", "warn", "error", "fatal"],
        "Invalid minimum log level",
    )?;
    if stacks != 0 && port.kind(stacks)? != "boolean" {
        return Err(invalid("Invalid error-stack policy"));
    }
    let exporters = port.read(parent, "exporters", false)?;
    let exporters = if exporters == 0 || port.kind(exporters)? == "object" && port.value(exporters)?.is_null() {
        port.slot("literal", json!([]))?
    } else {
        exporters
    };
    let mut fields = Fields::new();
    for (field, slot) in [
        ("mode", mode),
        ("exporters", exporters),
        ("content", content),
        ("minimumLogLevel", level),
        ("includeErrorStacks", stacks),
    ] {
        put(&mut fields, field, slot);
    }
    for field in ["processors", "redactors", "openSpan"] {
        let input = port.read(parent, field, false)?;
        let captured = port.capture(field, input, parent)?;
        if !matches!(field, "processors" | "redactors") || port.host("length", json!(captured))? != 0 {
            put(&mut fields, field, captured);
        }
    }
    Ok(fields)
}

fn validate(port: &mut Options<'_, '_>, slot: u64, allowed: &[&str], message: &str) -> Result<(), Value> {
    if slot != 0 && port.value(slot)?.as_str().is_none_or(|value| !allowed.contains(&value)) {
        return Err(invalid(message));
    }
    Ok(())
}

fn timeout(port: &mut Options<'_, '_>, parent: u64, key: &str, default: Option<u32>) -> Result<u64, Value> {
    let slot = port.read(parent, key, false)?;
    if slot == 0 {
        return default.map_or(Ok(0), |value| port.slot("literal", json!(value)));
    }
    if !positive(&port.value(slot)?, 2_147_483_647.0) {
        return Err(policy_fault(
            "RangeError",
            "Timeout must be a bounded integer number of milliseconds",
        ));
    }
    Ok(slot)
}
