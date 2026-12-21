use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub(super) fn dispatch(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let deadline = number(input.get(1).unwrap_or(&Value::Null));
    match input.get(0).and_then(Value::as_str) {
        Some("admit") => {
            let remaining = deadline - clock(host)?;
            if flag(host, "callerAborted")? {
                return Err(fault("aborted"));
            }
            if !remaining.is_finite() || remaining <= 0.0 {
                return Err(fault("timed-out"));
            }
            Ok(json!(remaining.ceil()))
        }
        Some("check") => {
            if clock(host)? >= deadline {
                host("cancel", Value::Null)?;
            }
            if flag(host, "scopeAborted")? {
                return Err(fault(reason(deadline, host)?));
            }
            Ok(Value::Null)
        }
        Some("reason") => Ok(json!(reason(deadline, host)?)),
        _ => Err(policy_fault("Error", "Unknown deadline transition")),
    }
}

fn reason(deadline: f64, host: &mut PolicyEffect<'_>) -> Result<&'static str, Value> {
    if flag(host, "callerAborted")? {
        Ok("aborted")
    } else if flag(host, "scopeAborted")? || clock(host)? >= deadline {
        Ok("timed-out")
    } else {
        Ok("failed")
    }
}

fn clock(host: &mut PolicyEffect<'_>) -> Result<f64, Value> {
    host("clock", Value::Null).map(|value| number(&value))
}

fn number(value: &Value) -> f64 {
    value.as_str().and_then(|value| value.parse().ok()).unwrap_or(f64::NAN)
}

fn flag(host: &mut PolicyEffect<'_>, effect: &str) -> Result<bool, Value> {
    Ok(host(effect, Value::Null)? == true)
}

fn fault(reason: &str) -> Value {
    policy_fault("BoundaryFailure", reason)
}
