//! Resource admission policies for a run ledger.
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

const LIMITS: [&str; 4] = [
    "maxModelCalls",
    "maxAttemptsPerCall",
    "maxToolCalls",
    "maxSerializedBytes",
];

fn positive(value: &Value, name: &str) -> Result<f64, Fault> {
    value
        .as_f64()
        .filter(|value| super::is_safe_integer(*value) && *value >= 1.0)
        .ok_or_else(|| Fault::new("RangeError", format!("{name} must be a positive safe integer")))
}

pub(crate) fn limits(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut output = serde_json::Map::new();
    for name in LIMITS {
        let value = host(name, Value::Null)?;
        if value.is_null() || value.as_str() == Some("auto") {
            output.insert(name.into(), Value::Null);
        } else {
            output.insert(name.into(), json!(positive(&value, name)?));
        }
    }
    Ok(Value::Object(output))
}

pub(super) fn limit_message(input: &Value) -> Value {
    let kind = input.get(0).and_then(Value::as_str).unwrap_or_default();
    let used = input.get(1).and_then(Value::as_f64).unwrap_or_default();
    let Some(limit) = input.get(2).and_then(Value::as_f64) else {
        return Value::Null;
    };
    let reached = match kind {
        "model" | "tool" => used >= limit,
        _ => used > limit,
    };
    if !reached {
        return Value::Null;
    }
    let description = match kind {
        "model" => format!("run exceeded {limit} logical model calls"),
        "tool" => format!("run exceeded {limit} tool calls"),
        "attempt" => {
            let id = input.get(3).and_then(Value::as_str).unwrap_or_default();
            format!("model call '{id}' exceeded {limit} attempts")
        }
        _ => format!("run ledger exceeded {limit} serialized bytes"),
    };
    json!(description)
}

fn finalize(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    host("close", Value::Null)?;
    loop {
        let operation = host("unfinished", Value::Null)?;
        if operation.is_null() {
            break;
        }
        let kind = operation.get(0).and_then(Value::as_str).unwrap_or_default();
        let id = operation.get(1).and_then(Value::as_str).unwrap_or_default();
        host(
            "missing",
            json!(format!("{kind} operation '{id}' closed without a terminal event")),
        )?;
    }
    host("end", Value::Null)?;
    if input.as_str() == Some("operational") {
        host("capture", Value::Null)?;
        return Ok(json!(false));
    }
    Ok(json!(true))
}

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "ledgerLimits" => limits(host),
        "ledgerLimitMessage" => Ok(limit_message(input)),
        "ledgerFinalize" => finalize(input, host),
        "ledgerCapture" => host("capture", Value::Null),
        _ => Err(Fault::new("TypeError", "Unknown accounting operation")),
    }
}
