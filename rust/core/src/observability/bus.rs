use crate::{io::bridge::sync_policy::Fault, observation::string};
use serde_json::{Map, Value, json};

pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    Ok(match operation {
        "busReceipt" => receipt(input),
        "safeFailure" => failure(input),
        "busHealthState" => health(input),
        "busMode" => enum_value(input, &["operational", "reliable", "audit"], "invalid observation mode")?,
        "busLogLevel" => enum_value(
            input,
            &["trace", "debug", "info", "warn", "error", "fatal"],
            "invalid minimum log level",
        )?,
        "busContent" => enum_value(
            input,
            &["none", "metadata", "redacted", "full"],
            "invalid observation content policy",
        )?,
        "busLimit" => limit(input)?,
        "busComponentId" => json!(component_id(string(Some(input)))),
        "busRequiredBoundary" => required_boundary(input),
        "busEnvelope" => json!(input.get(0) == input.get(1)),
        "busFlushOutcome" => flush(input),
        _ => return Err(Fault::invalid("unknown observation bus policy operation")),
    })
}

pub(super) fn receipt(input: &Value) -> Value {
    let mut result = Map::new();
    for key in ["eventId", "status"] {
        if let Some(value) = input.get(key) {
            result.insert(key.into(), value.clone());
        }
    }
    result.insert(
        "durable".into(),
        json!(
            input.get("status").is_some_and(|value| value == "accepted")
                && input.get("boundary").is_some_and(|value| value != "none")
        ),
    );
    for key in ["boundary", "reason"] {
        if let Some(value) = input.get(key) {
            result.insert(key.into(), value.clone());
        }
    }
    Value::Object(result)
}

fn failure(input: &Value) -> Value {
    let source = input.get("source").unwrap_or(&Value::Null);
    let kind = match string(source.get("type")) {
        kind @ ("AbortError" | "Error" | "RangeError" | "TypeError") => kind,
        _ => "Error",
    };
    let mut safe = Map::from_iter([
        ("type".into(), json!(kind)),
        ("message".into(), json!(input.get("message"))),
    ]);
    if let Some(code) = source.get("code").filter(|code| {
        matches!(
            code.as_str(),
            Some(
                "ABORT_ERR"
                    | "ECONNREFUSED"
                    | "ECONNRESET"
                    | "EHOSTUNREACH"
                    | "ENETUNREACH"
                    | "ETIMEDOUT"
                    | "OBSERVABILITY_EXPORT_FAILED"
                    | "OBSERVABILITY_FLUSH_TIMEOUT"
                    | "OBSERVABILITY_PROCESSOR_FAILED"
                    | "OTEL_PROVIDER_UNCONFIGURED"
            )
        )
    }) {
        safe.insert("code".into(), code.clone());
    }
    for key in ["retryable", "status"] {
        if let Some(value) = source.get(key) {
            safe.insert(key.into(), value.clone());
        }
    }
    Value::Object(safe)
}

pub(super) fn health(input: &Value) -> Value {
    let counters = input.get("counters").unwrap_or(&Value::Null);
    let above_zero = |name| {
        counters
            .get(name)
            .and_then(Value::as_f64)
            .is_some_and(|value| value > 0.0)
    };
    let state = if input.get("closed") == Some(&Value::Bool(true)) {
        "closed"
    } else if counters.get("requiredFailure") == Some(&Value::Bool(true))
        || ["criticalRejected", "flushTimeouts"].into_iter().any(above_zero)
    {
        "failed"
    } else if [
        "processorFailures",
        "exporterFailures",
        "droppedVerbose",
        "droppedNormal",
    ]
    .into_iter()
    .any(above_zero)
    {
        "degraded"
    } else {
        "healthy"
    };
    json!(state)
}

pub(super) fn enum_value(input: &Value, allowed: &[&str], message: &str) -> Result<Value, Fault> {
    if input.as_str().is_some_and(|value| allowed.contains(&value)) {
        Ok(input.clone())
    } else {
        Err(Fault::invalid(message))
    }
}

pub(super) fn limit(input: &Value) -> Result<Value, Fault> {
    let name = string(input.get(0));
    let fallback = match name {
        "maxQueueEvents" | "flushTimeoutMs" => 10_000,
        "maxQueueBytes" => 16 * 1024 * 1024,
        "maxBatchEvents" => 256,
        "maxBatchBytes" => 512 * 1024,
        "shutdownTimeoutMs" => 30_000,
        _ => return Err(Fault::invalid("unknown observation bus limit")),
    };
    let value = if input.get(2) == Some(&Value::Bool(true)) {
        Some(fallback)
    } else {
        input.get(1).and_then(Value::as_u64)
    };
    value
        .filter(|n| (1..=crate::observation::MAX_SAFE_INTEGER).contains(n))
        .map(|n| json!(n))
        .ok_or_else(|| Fault::new("RangeError", format!("{name} must be a positive safe integer")))
}

pub(super) fn component_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(super) fn required_boundary(input: &Value) -> Value {
    let rank = input
        .as_array()
        .into_iter()
        .flatten()
        .map(|value| match value.as_str() {
            Some("local-durable") => 1,
            Some("remote-acknowledged") => 2,
            _ => 0,
        })
        .max();
    json!(match rank {
        Some(1) => "local-durable",
        Some(2) => "remote-acknowledged",
        _ => "none",
    })
}

pub(super) fn flush(input: &Value) -> Value {
    let failed = input.get("failed") == Some(&Value::Bool(true));
    let timed_out = input.get("timedOut") == Some(&Value::Bool(true));
    let entries = input
        .get("pending")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let required = input
        .get("required")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let skipped = input
        .get("skipped")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let pending = entries.iter().filter_map(Value::as_array).flatten();
    let required_complete = !pending.clone().any(|id| required.contains(id));
    let called_complete = !failed && !timed_out && pending.clone().all(|id| skipped.contains(id));
    json!({
        "step": { "complete": called_complete, "paced": input.get("paced"), "progressed": input.get("progressed") },
        "complete": !failed && !timed_out && entries.is_empty(),
        "requiredComplete": required_complete,
        "exportedEvents": input.get("exportedEvents"),
        "pendingEvents": entries.len(),
        "rejectedCritical": input.get("rejectedCritical"),
        "timedOut": timed_out,
    })
}
