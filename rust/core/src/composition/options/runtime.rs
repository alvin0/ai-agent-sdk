use super::{Options, absent, invalid, positive};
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

const MODE: &str = "operational";

pub(super) fn start(input: &Value) -> PolicyResult {
    let installed = input
        .as_array()
        .is_some_and(|rows| crate::composition::provider::installed(rows));
    Ok(json!({
        "mode": MODE,
        "startupTimeoutMs": STARTUP_TIMEOUT_MS,
        "closeTimeoutMs": CLOSE_TIMEOUT_MS,
        "installed": installed,
    }))
}

pub(super) fn keys(input: &Value) -> PolicyResult {
    let allowed = if input.get("observation") == Some(&Value::Bool(true)) {
        OBSERVATION
    } else {
        ROOT
    };
    super::verify_keys(input.get("keys").unwrap_or(&Value::Null), allowed, UNSUPPORTED)?;
    Ok(Value::Null)
}

pub(super) fn bound(value: &Value) -> PolicyResult {
    if !positive(value, 2_147_483_647.0) {
        return Err(policy_fault(
            "RangeError",
            "Timeout must be a bounded integer number of milliseconds",
        ));
    }
    Ok(Value::Null)
}

pub(super) fn delivery(input: &Value) -> PolicyResult {
    let mode = input.get("mode").filter(|v| !v.is_null());
    validate(
        mode,
        &["operational", "reliable", "audit"],
        "Invalid observation delivery mode",
    )?;
    validate(
        input.get("content"),
        &["none", "metadata"],
        "Invalid observation content policy",
    )?;
    validate(
        input.get("minimumLogLevel"),
        &["trace", "debug", "info", "warn", "error", "fatal"],
        "Invalid minimum log level",
    )?;
    if input.get("includeErrorStacks").is_some_and(|value| !value.is_boolean()) {
        return Err(invalid("Invalid error-stack policy"));
    }
    Ok(Value::Null)
}

fn validate(value: Option<&Value>, allowed: &[&str], message: &str) -> Result<(), Value> {
    if value.is_some_and(|value| value.as_str().is_none_or(|value| !allowed.contains(&value))) {
        return Err(invalid(message));
    }
    Ok(())
}
