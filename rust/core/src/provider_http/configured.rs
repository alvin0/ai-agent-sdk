use super::policy::{Fault, Host as PolicyHost};
use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};

pub(super) async fn connect(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, HostError> {
    let auth = super::auxiliary::resolve_auth(host, signal, input).await?;
    let static_models = host.call("mergeAuth", auth, signal).await?;
    if static_models != Value::Bool(true) {
        host.call("models", Value::Null, signal).await?;
    }
    Ok(Value::Null)
}

pub(super) async fn catalog(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    loop {
        let admission = signal.race(host.call("admit", Value::Null, signal)).await?;
        match admission.as_str() {
            Some("ready") => return Ok(Value::Null),
            Some("follow") => {
                let completed = signal.race(host.call("follow", Value::Null, signal)).await?;
                if completed == Value::Bool(true) {
                    return Ok(Value::Null);
                }
            }
            Some("lead") => {
                let result = signal.race(host.call("discover", Value::Null, signal)).await;
                let outcome = match &result {
                    Ok(_) => "success",
                    Err(HostError::Aborted(_)) => "aborted",
                    Err(_) => "failed",
                };
                host.call("finish", json!(outcome), &AbortSignal::default()).await?;
                return match result {
                    Err(error @ HostError::Aborted(_)) => Err(error),
                    _ => Ok(Value::Null),
                };
            }
            _ => return Err(HostError::Other("Invalid HTTP catalog admission".into())),
        }
    }
}

/// Without discovery a missing fixed catalog yields a fresh empty result.
pub(super) fn empty_catalog(discovery: bool) -> bool {
    !discovery
}

pub(super) fn admit_catalog(state: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    if empty_catalog(state.get("enabled") != Some(&Value::Bool(false))) {
        host.call("empty", Value::Null)?;
        return Ok(json!("ready"));
    }
    match catalog_action(state, true) {
        "cached" => host.call("cached", Value::Null).map(|_| json!("ready")),
        "empty" => host.call("empty", Value::Null).map(|_| json!("ready")),
        _ if state.get("inflight") == Some(&Value::Bool(true)) => {
            host.call("follow", Value::Null).map(|_| json!("follow"))
        }
        _ => host.call("lead", Value::Null).map(|_| json!("lead")),
    }
}

pub(super) fn finish_catalog(input: &Value, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    let mut state = input.get(1).cloned().unwrap_or_default();
    let now = state.get("now").cloned().unwrap_or_default();
    match input.get(0).and_then(Value::as_str) {
        Some("success") => host.call("publish", now),
        Some("failed") => {
            host.call("fail", now.clone())?;
            super::put(&mut state, "failedAt", now);
            host.call(catalog_action(&state, false), Value::Null)
        }
        _ => Ok(Value::Null),
    }
}

fn catalog_action(state: &Value, read: bool) -> &'static str {
    let number = |key| state.get(key).and_then(Value::as_f64);
    let now = number("now").unwrap_or(f64::NAN);
    let age = number("fetchedAt").map(|time| now - time);
    let ttl = number("ttl").unwrap_or(300_000.0);
    let stale_ttl = number("staleTtl").unwrap_or_default();
    let backed_off = number("failedAt").is_some_and(|time| now - time < number("backoff").unwrap_or(5_000.0));
    if read && age.is_some_and(|age| age < ttl) {
        "cached"
    } else if backed_off || !read {
        if age.is_some_and(|age| age < ttl + stale_ttl) {
            "cached"
        } else {
            "empty"
        }
    } else {
        "discover"
    }
}
