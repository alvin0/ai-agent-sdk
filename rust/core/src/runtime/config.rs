use serde_json::{Value, json};

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};

pub(crate) const DEFAULT_CODES: &[&str] = &["EMPTY_RESPONSE", "RATE_LIMIT", "SERVER", "TIMEOUT", "TRANSPORT"];
pub(crate) const DEFAULT_RETRIES: u32 = 5;
pub(crate) const INITIAL_MS: u32 = 500;
pub(crate) const MAX_MS: u32 = 10_000;
pub(crate) const JITTER: f64 = 0.1;
const MAX_TIMER: f64 = 2_147_483_647.0;

pub(super) fn retry(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let path = input.get("path").and_then(Value::as_str).unwrap_or_default();
    let present = input.get("present").and_then(Value::as_bool) == Some(true);
    let mut policy = if present {
        match host("mode", Value::Null)?.as_str() {
            Some("normal") => normal(path, host)?,
            Some("always") => {
                keys(host, "keys", &["mode", "maxRetries", "retryableCodes", "backoff"], path)?;
                json!({"mode": "always"})
            }
            _ => return Err(error(format!("{path}.mode must be \"normal\" or \"always\""))),
        }
    } else {
        json!({"mode": "normal", "maxRetries": DEFAULT_RETRIES, "retryableCodes": DEFAULT_CODES})
    };
    if let Some(policy) = policy.as_object_mut() {
        policy.extend(backoff(&format!("{path}.backoff"), present, host)?);
    }
    Ok(policy)
}

pub(crate) fn invalid_code<T: From<u8> + PartialEq>(length: Option<T>) -> bool {
    length.is_none_or(|value| value == T::from(0))
}

fn normal(path: &str, host: &mut PolicyEffect<'_>) -> PolicyResult {
    keys(host, "keys", &["mode", "maxRetries", "retryableCodes", "backoff"], path)?;
    let max = host("maxRetries", json!(DEFAULT_RETRIES))?;
    let codes_present = host("captureCodes", Value::Null)? == Value::Bool(true);
    let valid_max = max
        .as_f64()
        .is_some_and(|value| (0.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0);
    if !valid_max {
        return Err(error(format!("{path}.maxRetries must be a non-negative safe integer")));
    };
    let codes = if codes_present {
        if host("codeCount", Value::Null)?.as_f64() == Some(0.0) {
            return Err(error(format!("{path}.retryableCodes must not be empty")));
        }
        for (effect, message) in [
            ("codesInvalid", "must contain only non-empty strings"),
            ("codesDuplicate", "must not contain duplicates"),
        ] {
            if host(effect, Value::Null)? == Value::Bool(true) {
                return Err(error(format!("{path}.retryableCodes {message}")));
            }
        }
        host("copyCodes", Value::Null)?;
        Value::Null
    } else {
        json!(DEFAULT_CODES)
    };
    Ok(json!({"mode": "normal", "maxRetries": max, "retryableCodes": codes}))
}

fn backoff(path: &str, present: bool, host: &mut PolicyEffect<'_>) -> Result<serde_json::Map<String, Value>, Value> {
    let (initial, maximum, jitter) = if present {
        if host("captureBackoff", Value::Null)? == Value::Bool(true) {
            keys(
                host,
                "backoffKeys",
                &["initialDelayMs", "maxDelayMs", "jitterRatio"],
                path,
            )?;
        }
        (
            host("initialDelayMs", json!(INITIAL_MS))?,
            host("maxDelayMs", json!(MAX_MS))?,
            host("jitterRatio", json!(JITTER))?,
        )
    } else {
        (json!(INITIAL_MS), json!(MAX_MS), json!(JITTER))
    };
    let initial = delay(initial, path, "initialDelayMs")?;
    let maximum = delay(maximum, path, "maxDelayMs")?;
    let jitter =
        validate_backoff(initial, maximum, jitter.as_f64()).map_err(|message| error(format!("{path}.{message}")))?;
    Ok(serde_json::Map::from_iter([
        ("initialDelayMs".into(), json!(initial)),
        ("maxDelayMs".into(), json!(maximum)),
        ("jitterRatio".into(), json!(jitter)),
    ]))
}

fn keys(host: &mut PolicyEffect<'_>, effect: &str, allowed: &[&str], path: &str) -> Result<(), Value> {
    let keys = host(effect, Value::Null)?;
    let keys = keys.as_array().ok_or_else(|| error("invalid retry policy keys"))?;
    for key in keys.iter().filter_map(Value::as_str) {
        if !allowed.contains(&key) {
            return Err(error(format!("{path}: unknown key \"{key}\"")));
        }
    }
    Ok(())
}

fn valid_delay(value: f64) -> bool {
    value > 0.0 && value <= MAX_TIMER
}

pub(crate) fn validate_backoff(initial: f64, maximum: f64, jitter: Option<f64>) -> Result<f64, &'static str> {
    if !valid_delay(initial) || !valid_delay(maximum) {
        return Err("delay must be a positive finite number no greater than 2147483647");
    }
    if initial > maximum {
        return Err("initialDelayMs must be less than or equal to maxDelayMs");
    }
    jitter
        .filter(|value| (0.0..=1.0).contains(value))
        .ok_or("jitterRatio must be between 0 and 1")
}

fn delay(value: Value, path: &str, key: &str) -> Result<f64, Value> {
    value.as_f64().filter(|value| valid_delay(*value)).ok_or_else(|| {
        error(format!(
            "{path}.{key} must be a positive finite number no greater than {MAX_TIMER}"
        ))
    })
}

fn error(message: impl Into<String>) -> Value {
    policy_fault("Error", message)
}
