use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "install" => install(input, host),
        "setup" => setup(input, host),
        "setupFailure" => setup_failure(host),
        "activationFailure" => activation_failure(input, host),
        "cleanup" => cleanup(input, host),
        "claims" => claims(input, host),
        "closeRow" => Ok(close_row(input.get("id").unwrap_or(&Value::Null), input.get("code"))),
        _ => Err(policy_fault("Error", "Invalid provider activation operation")),
    }
}

fn install(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    for index in 0..input.as_u64().unwrap_or_default() {
        host("install", json!(index))?;
    }
    Ok(Value::Null)
}

fn setup(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("invoke", Value::Null)?;
    host("seal", Value::Null)?;
    let result = host("result", Value::Null)?;
    if result == "async" {
        host("asyncError", Value::Null)?;
    }
    if result == "invalid" {
        return Err(policy_fault("Error", "Invalid provider setup result"));
    }
    host("abort", Value::Null)?;
    let active = host("activeRoutes", Value::Null)?;
    let active = active.as_array().map_or(&[][..], Vec::as_slice);
    let expected = input.get("routes").and_then(Value::as_array);
    let covered = expected.is_some_and(|expected| expected.iter().all(|route| active.contains(route)));
    let embedding = input.get("embedding") == Some(&Value::Bool(true));
    if !covered || !embedding && expected.map_or(0, Vec::len) != active.len() {
        host("claimError", Value::Null)?;
    }
    host("success", Value::Null)
}

fn setup_failure(host: &mut PolicyEffect<'_>) -> PolicyResult {
    host("logFailure", Value::Null)?;
    host("rememberAbort", Value::Null)?;
    host("seal", Value::Null)?;
    if host("needsCleanup", Value::Null)? == true {
        host("cleanup", Value::Null)?;
    }
    Ok(Value::Null)
}

fn activation_failure(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let aborted = host("wasAborted", Value::Null)? == true;
    host("logFailure", json!(aborted))?;
    let current = host("currentCleanup", Value::Null)?;
    let count = host("beginRollback", Value::Null)?.as_u64().unwrap_or_default();
    let mut cleanup = Vec::new();
    if !current.is_null() {
        cleanup.push(current);
    }
    for index in (0..count).rev() {
        cleanup.push(host("rollback", json!(index))?);
    }
    let fallback = "CAPABILITY_STARTUP_FAILED";
    let code = if aborted {
        "CAPABILITY_STARTUP_ABORTED"
    } else {
        input.get("code").and_then(Value::as_str).unwrap_or(fallback)
    };
    let reason = if aborted {
        "aborted"
    } else if code == "CAPABILITY_STARTUP_TIMEOUT" {
        "timed-out"
    } else {
        "failed"
    };
    Ok(json!({
        "failureCode": code, "stage": "provider-setup", "reason": reason, "cleanup": cleanup,
        "component": {"kind": "provider-plugin", "id": input.get("id")},
    }))
}

fn cleanup(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let id = input.get("id").unwrap_or(&Value::Null);
    let admission = host("beginCleanup", Value::Null)?.as_u64().unwrap_or_default();
    if admission == 0 {
        let row = host("currentCleanup", Value::Null)?;
        return Ok(if row.is_null() { close_row(id, None) } else { row });
    }
    let result = cleanup_effects(host, admission == 1, input.get("embedding") == Some(&Value::Bool(true)));
    host("releasePhase", Value::Null)?;
    let code = result.unwrap_or_else(|_| json!("CAPABILITY_CLEANUP_FAILED"));
    Ok(close_row(id, Some(&code)))
}

fn cleanup_effects(host: &mut PolicyEffect<'_>, rollback: bool, embedding: bool) -> PolicyResult {
    if rollback {
        host("rememberAbort", Value::Null)?;
        host("rollbackDeadline", Value::Null)?;
    }
    let has_callback = host("hasCleanup", Value::Null)? == true;
    let expired = (embedding || has_callback) && host("expired", Value::Null)? == true;
    if embedding {
        let count = host("cleanupCount", Value::Null)?.as_u64().unwrap_or_default();
        for index in (0..count).rev() {
            host("releaseRoute", json!(index))?;
        }
    }
    if expired {
        return Ok(json!("CAPABILITY_CLEANUP_TIMEOUT"));
    }
    if has_callback && host("invokeCleanup", Value::Null)? == true {
        return Ok(json!("PROVIDER_CLEANUP_ASYNC_UNSUPPORTED"));
    }
    Ok(Value::Null)
}

fn close_row(id: &Value, code: Option<&Value>) -> Value {
    let mut row = json!({"kind": "provider-registration", "id": id, "status": "closed"});
    if let Some(code) = code.and_then(Value::as_str) {
        let status = if code == "CAPABILITY_CLEANUP_TIMEOUT" {
            "timed-out"
        } else {
            "failed"
        };
        if let Some(fields) = row.as_object_mut() {
            fields.insert("status".into(), json!(status));
            fields.insert("error".into(), json!({
                "code": code, "stage": "provider-cleanup", "message": "Provider cleanup did not complete synchronously",
            }));
        }
    }
    row
}

fn claims(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let rows = host("routes", json!(128))?;
    let rows = rows.as_array().map_or(&[][..], Vec::as_slice);
    let allowed = input.get("allowed").and_then(Value::as_array);
    let mut seen = HashSet::new();
    if let Some(occupied) = input.get("occupied").and_then(Value::as_array) {
        seen.extend(occupied.iter().filter_map(Value::as_str));
    }
    if rows.is_empty() {
        return host("claimError", Value::Null);
    }
    for route in rows {
        let route = super::bounded_text(route, 256)
            .ok_or_else(|| policy_fault("TypeError", "Invalid bounded composition text"))?;
        if !allowed.is_some_and(|allowed| allowed.iter().any(|value| value == route)) || !seen.insert(route) {
            return host("claimError", Value::Null);
        }
    }
    Ok(json!(rows))
}
