use std::collections::HashMap;

use crate::io::bridge::{BridgeTask, PolicyEffect, PolicyResult, SyncEffects, callback_error, policy_fault};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};

const BOUNDARIES: [&str; 3] = ["none", "local-durable", "remote-acknowledged"];
const INVALID: &str = "CAPABILITY_STARTUP_FAILED";

fn invalid(code: &str) -> Value {
    json!({"failureCode": code, "stage": "preflight", "reason": "invalid"})
}

fn boundary(value: &Value) -> bool {
    value.as_str().is_some_and(|text| BOUNDARIES.contains(&text))
}

fn read(effect: &mut PolicyEffect<'_>, slot: &Value, field: &str) -> PolicyResult {
    effect("exporterField", json!([slot, field]))
}

fn abort(effect: &mut PolicyEffect<'_>) -> Result<(), Value> {
    effect("checkAbort", Value::Null).map(|_| ())
}

pub(super) fn metadata(effect: &mut PolicyEffect<'_>, slot: &Value) -> PolicyResult {
    let id = read(effect, slot, "id")?;
    if super::bounded_text(&id, 256).is_none() {
        return Err(invalid(INVALID));
    }
    let value = read(effect, slot, "supportedBoundaries")?;
    let supported = value.as_array().ok_or_else(|| invalid(INVALID))?;
    if supported.is_empty()
        || supported.len() > BOUNDARIES.len()
        || supported
            .iter()
            .enumerate()
            .any(|(index, value)| !boundary(value) || supported.iter().take(index).any(|prior| prior == value))
    {
        return Err(invalid(INVALID));
    }
    Ok(json!({"id": id, "supportedBoundaries": supported}))
}

pub(super) fn identities(effect: &mut PolicyEffect<'_>) -> PolicyResult {
    abort(effect)?;
    let count = effect("registrations", json!(128))?;
    let count = count
        .as_u64()
        .filter(|&count| count <= 128)
        .ok_or_else(|| invalid(INVALID))?;
    let mut registrations = Vec::new();
    let mut ids = HashMap::new();
    for index in 0..count {
        abort(effect)?;
        let slot = json!(index);
        effect("source", slot.clone())?;
        if read(effect, &slot, "kind")? != "observation-exporter" {
            return Err(invalid("CAPABILITY_KIND_MISMATCH"));
        }
        if read(effect, &slot, "apiVersion")?.as_f64()
            != Some(f64::from(super::facade_constants::OBSERVATION_EXPORTER_API_VERSION))
        {
            return Err(invalid("CAPABILITY_API_UNSUPPORTED"));
        }
        let exporter = metadata(effect, &slot)?;
        let id = exporter
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(INVALID))?;
        if let Some(first) = ids.insert(id.to_owned(), index) {
            let mut error = invalid("CAPABILITY_ID_CONFLICT");
            if let Some(fields) = error.as_object_mut() {
                fields.insert(
                    "conflict".into(),
                    json!({
                        "namespace": "observation-exporter-id", "key": "[redacted]",
                        "firstIndex": first, "secondIndex": index,
                    }),
                );
            }
            return Err(error);
        }
        registrations.push(registration(effect, &slot, exporter)?);
    }
    abort(effect)?;
    Ok(json!(registrations))
}

fn registration(effect: &mut PolicyEffect<'_>, slot: &Value, exporter: Value) -> PolicyResult {
    let field = |effect: &mut PolicyEffect<'_>, field| effect("registrationField", json!([slot, field]));
    let ownership = field(effect, "ownership")?;
    let requirement = field(effect, "requirement")?;
    let selected = field(effect, "boundary")?;
    if !boundary(&selected)
        || !matches!(ownership.as_str(), Some("owned" | "borrowed"))
        || !matches!(requirement.as_str(), Some("required" | "best-effort"))
    {
        return Err(invalid(INVALID));
    }
    if !exporter
        .get("supportedBoundaries")
        .and_then(Value::as_array)
        .is_some_and(|items| items.contains(&selected))
    {
        return Err(invalid("OBSERVATION_BOUNDARY_UNSUPPORTED"));
    }
    Ok(json!({"exporter": exporter, "ownership": ownership, "requirement": requirement, "boundary": selected}))
}

pub(super) fn methods(effect: &mut PolicyEffect<'_>, input: &Value) -> PolicyResult {
    let count = input.as_u64().ok_or_else(|| invalid(INVALID))?;
    for index in 0..count {
        for key in ["ready", "stage", "export", "shutdown"] {
            abort(effect)?;
            effect("method", json!([index, key, key == "export"]))?;
        }
        abort(effect)?;
    }
    abort(effect)?;
    Ok(Value::Null)
}

pub fn task(operation: &str, input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let operation = operation.to_owned();
    let input = crate::js_json_utf16::from_host(input)?;
    Ok(BridgeTask::new(sync, move |host, signal| async move {
        match operation.as_str() {
            "deliveryCheckpoint" => super::run_checkpoint(&host, &input, &signal).await,
            "runtimeClose" => super::close_runtime(&host, &signal).await,
            "runtimeStartup" => super::start_runtime(&host, &signal).await,
            "memoryPersistence" => super::run_memory(&host, &input, &signal).await,
            _ => run_exporters(&host, &operation, &input, &signal).await,
        }
    }))
}

/// Drive readiness in registration order and shut down owned exporters in reverse order.
pub async fn run_exporters(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> PolicyResult {
    match operation {
        "exporterReady" => {
            let count = input
                .as_u64()
                .ok_or_else(|| policy_fault("Error", "Invalid exporter count"))?;
            for index in 0..count {
                let reply = host.call("ready", json!(index), signal).await.map_err(callback_error)?;
                if let Some(reason) = reply.as_str() {
                    return Err(ready_failure(index, reason));
                }
            }
            Ok(Value::Null)
        }
        "exporterClose" => {
            let owned = input
                .as_array()
                .ok_or_else(|| policy_fault("Error", "Invalid exporter ownership"))?;
            let mut result = Vec::new();
            for (index, owned) in owned.iter().enumerate().rev() {
                if owned != &Value::Bool(true) {
                    continue;
                }
                let reply = host
                    .call("shutdown", json!(index), signal)
                    .await
                    .map_err(callback_error)?;
                result.push(close_row(index, reply.as_str()));
            }
            Ok(json!(result))
        }
        _ => Err(policy_fault("Error", "Unknown Core composition task")),
    }
}

fn ready_failure(index: u64, reason: &str) -> Value {
    let code = match reason {
        "aborted" => "CAPABILITY_STARTUP_ABORTED",
        "timed-out" => "CAPABILITY_STARTUP_TIMEOUT",
        _ => INVALID,
    };
    json!({
        "failureCode": code, "reason": reason, "stage": "exporter-ready",
        "component": {"kind": "observation-exporter", "id": format!("exporter-{index}")},
    })
}

fn close_row(index: usize, reason: Option<&str>) -> Value {
    let id = format!("exporter-{index}");
    let Some(reason) = reason else {
        return json!({"kind": "observation-exporter", "id": id, "status": "closed"});
    };
    let (status, code) = if reason == "timed-out" {
        ("timed-out", "CAPABILITY_CLEANUP_TIMEOUT")
    } else {
        ("failed", "CAPABILITY_CLEANUP_FAILED")
    };
    json!({
        "kind": "observation-exporter", "id": id, "status": status,
        "error": {"code": code, "stage": "exporter-shutdown",
                  "message": "Observation exporter shutdown did not complete"},
    })
}
