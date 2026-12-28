use crate::io::bridge::{PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(crate) fn mode(input: &Value) -> PolicyResult {
    let mode = input.get("mode").and_then(Value::as_str).unwrap_or_default();
    if !matches!(mode, "operational" | "reliable" | "audit") {
        return Err(policy_fault("TypeError", "Invalid observation delivery mode"));
    }
    let required: Vec<_> = input
        .get("registrations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get(0).is_some_and(|requirement| requirement == "required"))
        .filter_map(|row| row.get(1).and_then(Value::as_str))
        .collect();
    if mode == "operational" {
        if required.is_empty() {
            return Ok(json!("none"));
        }
        return Err(policy_fault(
            "TypeError",
            "Operational observation exporters must be best-effort",
        ));
    }
    if !required.iter().any(|boundary| *boundary != "none") {
        return Err(policy_fault(
            "TypeError",
            format!("{mode} observation requires a durable required exporter"),
        ));
    }
    let weakest = required.into_iter().min_by_key(|value| match *value {
        "remote-acknowledged" => 2,
        "local-durable" => 1,
        _ => 0,
    });
    Ok(json!(weakest))
}

pub(crate) fn health(input: &Value) -> Value {
    let seen = |path: &str| {
        input
            .pointer(path)
            .and_then(Value::as_f64)
            .is_some_and(|count| count > 0.0)
    };
    let critical = seen("/queue/criticalRejected");
    let timed_out = seen("/delivery/flushTimeouts");
    let processing = seen("/processorFailures");
    let exporting = seen("/delivery/exporterFailures") || seen("/stagingFailures");
    let required_failed = input.pointer("/delivery/requiredFailure") == Some(&Value::Bool(true));
    let state = if input.get("sealed") == Some(&Value::Bool(true)) {
        "closed"
    } else if critical || timed_out || required_failed {
        "failed"
    } else if processing || exporting || seen("/queue/evictedVerbose") || seen("/queue/evictedNormal") {
        "degraded"
    } else {
        "healthy"
    };
    let failure = if critical {
        Some(("OBSERVABILITY_CAPTURE_REJECTED", "Observation queue capacity exhausted"))
    } else if timed_out {
        Some(("OBSERVABILITY_FLUSH_TIMEOUT", "Observation flush timed out"))
    } else if processing {
        Some(("OBSERVATION_PROCESSOR_FAILED", "Observation processor did not complete"))
    } else if exporting {
        Some(("OBSERVABILITY_EXPORT_FAILED", "Observation exporter did not complete"))
    } else {
        None
    };
    json!({"state": state, "lastFailure": failure.map(|(code, message)| {
        json!({"type": "Error", "code": code, "message": message})
    })})
}

pub(crate) fn snapshot(input: &Value) -> Value {
    let queue = input.get("queue").unwrap_or(&Value::Null);
    let delivery = input.get("delivery").unwrap_or(&Value::Null);
    let state = health(input);
    let failures = |key: &str| input.pointer(key).and_then(Value::as_f64).unwrap_or_default();
    let exporters = super::observation_counter(failures("/delivery/exporterFailures"), failures("/stagingFailures"));
    let mut snapshot = json!({"state":state.get("state"),"queuedEvents":queue.get("queuedItems"),
        "queuedBytes":queue.get("queuedBytes"),"accepted":queue.get("accepted"),"exported":delivery.get("exported"),
        "droppedVerbose":queue.get("evictedVerbose"),"droppedNormal":queue.get("evictedNormal"),
        "criticalRejected":queue.get("criticalRejected"),"processorFailures":input.get("processorFailures"),
        "exporterFailures":exporters, "flushTimeouts":delivery.get("flushTimeouts")});
    let Some(fields) = snapshot.as_object_mut() else {
        return snapshot;
    };
    for (owner, key) in [(delivery, "lastExportAt"), (&state, "lastFailure")] {
        if let Some(value) = owner.get(key).filter(|value| !value.is_null()) {
            fields.insert(key.into(), value.clone());
        }
    }
    snapshot
}

pub(super) fn terminal_delivery(input: &Value) -> PolicyResult {
    let prior = input.get("prior").unwrap_or(&Value::Null);
    let terminal = input.get("terminal").unwrap_or(&Value::Null);
    let policy = input.get("policy").unwrap_or(&Value::Null);
    let accepted = terminal.get("status").is_some_and(|status| status == "accepted");
    let durable = terminal.get("durable") == Some(&Value::Bool(true));
    let boundary = terminal.get("boundary").unwrap_or(&Value::Null);
    let mode = policy.get("mode").and_then(Value::as_str).unwrap_or_default();
    let operational = mode == "operational";
    let required = policy.get("requiredBoundary").unwrap_or(&Value::Null);
    let valid = if accepted && !operational {
        durable && rank(boundary) >= rank(required)
    } else {
        !durable && boundary == "none"
    };
    if !valid
        || operational != (*required == "none")
        || terminal.get("runId") != input.get("runId")
        || prior.get("mode") != policy.get("mode")
        || prior.get("requiredBoundary") != Some(required)
    {
        return Err(policy_fault(
            "DeliveryDataError",
            "Observation delivery data is invalid",
        ));
    }
    let reached = reached(prior.get("reachedBoundary"), boundary, operational, accepted && durable);
    let pending = saturating_add(
        prior.get("pendingCritical"),
        terminal.pointer("/delivery/pendingRequired"),
    );
    let mut result = json!({
        "mode": mode, "requiredBoundary": required, "reachedBoundary": reached,
        "complete": prior.get("complete") == Some(&Value::Bool(true)) && accepted && pending == 0
            && (operational || durable),
        "acceptedCritical": saturating_add(prior.get("acceptedCritical"), Some(&json!(u8::from(accepted)))),
        "rejectedCritical": saturating_add(prior.get("rejectedCritical"), Some(&json!(u8::from(!accepted)))),
        "pendingCritical": pending,
    });
    if let Some(last) = failure(prior, terminal, accepted)
        && let Some(properties) = result.as_object_mut()
    {
        properties.insert("lastFailure".into(), last);
    }
    Ok(result)
}

fn reached(prior: Option<&Value>, boundary: &Value, operational: bool, durable: bool) -> Value {
    let prior = prior.unwrap_or(&Value::Null);
    if operational {
        return prior.clone();
    }
    if !durable {
        return json!("none");
    }
    if prior == "none" {
        return boundary.clone();
    }
    if boundary == "none" || rank(prior) <= rank(boundary) {
        prior.clone()
    } else {
        boundary.clone()
    }
}

fn rank(boundary: &Value) -> u8 {
    match boundary.as_str() {
        Some("remote-acknowledged") => 2,
        Some("local-durable") => 1,
        _ => 0,
    }
}

fn failure(prior: &Value, terminal: &Value, accepted: bool) -> Option<Value> {
    if accepted {
        return prior.get("lastFailure").cloned();
    }
    let code = if terminal.get("reason").is_some_and(|reason| reason == "capacity") {
        "OBSERVABILITY_CAPTURE_REJECTED"
    } else {
        "OBSERVABILITY_EXPORT_FAILED"
    };
    Some(json!({"type":"Error", "message":"Agent operation failed", "code":code}))
}

fn saturating_add(left: Option<&Value>, right: Option<&Value>) -> u64 {
    super::common::counter(
        left.map_or(0.0, |value| value.as_f64().unwrap_or(f64::NAN)),
        right.map_or(0.0, |value| value.as_f64().unwrap_or(f64::NAN)),
    )
}
