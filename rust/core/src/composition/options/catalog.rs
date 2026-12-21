use super::{Fields, Options, absent, invalid, positive, put};
use crate::composition::facade_constants::MODEL_CATALOG_DEFAULTS;
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(in crate::composition) fn options(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut port = Options { host };
    let mut result = Fields::new();
    let refresh = if absent(input) {
        Value::Null
    } else {
        port.keys(1, &["signal", "refresh"], "MODEL_CATALOG_OPTIONS_INVALID")?;
        let signal = port.read(1, "signal", false)?;
        put(&mut result, "signal", port.capture("signal", signal, 1)?);
        let refresh = port.read(1, "refresh", false)?;
        port.value(refresh)?
    };
    let refresh = if refresh.is_null() { json!("if-stale") } else { refresh };
    if !matches!(refresh.as_str(), Some("if-stale" | "force")) {
        return Err(invalid("MODEL_CATALOG_OPTIONS_INVALID"));
    }
    put(&mut result, "refresh", port.slot("literal", refresh)?);
    port.record(result)
}

pub(in crate::composition) fn policy(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut result = serde_json::Map::new();
    for (name, default, allow_zero) in MODEL_CATALOG_DEFAULTS {
        let configured = host("duration", json!(name))?;
        let value = if configured.is_null() {
            json!(default)
        } else {
            configured
        };
        if !(positive(&value, 2_147_483_647.0) || allow_zero && value.as_f64() == Some(0.0)) {
            return Err(policy_fault(
                "RangeError",
                "Timeout must be a bounded integer number of milliseconds",
            ));
        }
        result.insert(name.into(), value);
    }
    let base = result.get("failureRetryMs").and_then(Value::as_f64);
    let cap = result.get("maxFailureRetryMs").and_then(Value::as_f64);
    if base > cap {
        return Err(policy_fault("RangeError", "Model catalog retry base exceeds its cap"));
    }
    Ok(Value::Object(result))
}

pub(in crate::composition) fn route(input: &Value) -> PolicyResult {
    if crate::composition::bounded_text(input, 256).is_none() {
        return Err(invalid("MODEL_CATALOG_ROUTE_UNAVAILABLE"));
    }
    Ok(input.clone())
}
