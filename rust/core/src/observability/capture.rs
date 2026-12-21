use super::bus::{health, receipt};
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "busCapture" => capture(host),
        "busEnqueue" => enqueue(input, host),
        "busStage" => stage(input, host),
        "busApplyProcessors" => processors(input, host),
        "busHealth" => Ok(snapshot(input)),
        _ => Err(Fault::invalid("Unknown observation capture operation")),
    }
}

fn call(host: &mut Host<'_>, name: &str) -> Result<Value, Fault> {
    host(name, Value::Null)
}

fn enabled(host: &mut Host<'_>, name: &str) -> Result<bool, Fault> {
    Ok(call(host, name)? == Value::Bool(true))
}

fn capture(host: &mut Host<'_>) -> Result<Value, Fault> {
    let id = call(host, "eventId")?;
    if enabled(host, "closed")? {
        return Ok(rejected(&id, "closed"));
    }
    if !enabled(host, "prepare")? {
        call(host, "processorFailure")?;
        return Ok(rejected(&id, "processor-failed"));
    }
    let outcome = call(host, "enqueue")?;
    let captured = outcome.get("captured").cloned().unwrap_or_default();
    let result = if captured.get("status").is_some_and(|status| status == "accepted")
        && outcome.get("entry") == Some(&Value::Bool(true))
    {
        host("stage", captured)?
    } else {
        captured
    };
    call(host, "drain")?;
    Ok(result)
}

fn rejected(id: &Value, reason: &str) -> Value {
    receipt(&json!({ "eventId": id, "status": "rejected", "boundary": "none", "reason": reason }))
}

fn enqueue(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let bytes = count(input, "bytes");
    let retain = input.get("retain") == Some(&Value::Bool(true));
    let protected = input.get("protected") == Some(&Value::Bool(true));
    if bytes > count(input, "maxBatchBytes")
        || bytes > count(input, "maxQueueBytes")
        || (retain && !admit(protected, host)?)
    {
        if !protected {
            call(host, "capacityRejected")?;
            call(host, "notify")?;
        }
        return Ok(rejected(&call(host, "eventId")?, "capacity"));
    }
    call(host, "accepted")?;
    if retain {
        call(host, "insert")?;
    }
    call(host, "notify")?;
    Ok(receipt(
        &json!({ "eventId": call(host, "eventId")?, "status": "accepted", "boundary": "none" }),
    ))
}

fn admit(protected: bool, host: &mut Host<'_>) -> Result<bool, Fault> {
    loop {
        let value = call(host, "admission")?;
        match value.as_str() {
            Some("fits") => return Ok(true),
            Some("evict") => {
                let priority = call(host, "evict")?;
                if !protected {
                    host("dropped", priority)?;
                }
            }
            _ => return Ok(false),
        }
    }
}

fn stage(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut failed = false;
    for index in 0..count(input, "exporters") {
        if host("stage", json!(index))? != Value::Bool(false) {
            continue;
        }
        failed = true;
        call(host, "recordFailure")?;
        call(host, "settle")?;
        if enabled(host, "required")? {
            call(host, "prune")?;
            call(host, "criticalRejected")?;
            call(host, "notify")?;
            return Ok(rejected(&call(host, "eventId")?, "exporter-unavailable"));
        }
    }
    if failed && enabled(host, "settled")? {
        call(host, "prune")?;
    }
    Ok(input.get("captured").cloned().unwrap_or_default())
}

fn processors(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    call(host, "sanitize")?;
    if input.get("protected") == Some(&Value::Bool(true)) {
        return Ok(Value::Null);
    }
    for index in 0..count(input, "processors") {
        if host("transform", json!(index))? == Value::Bool(false) {
            let id = call(host, "id")?;
            let id = id.as_str().unwrap_or_default();
            return Err(Fault::invalid(format!("observation processor {id} returned undefined")));
        }
        if !enabled(host, "sanitizeReplacement")? {
            let id = call(host, "id")?;
            let id = id.as_str().unwrap_or_default();
            return Err(Fault::invalid(format!(
                "observation processor {id} changed the immutable event envelope"
            )));
        }
    }
    Ok(Value::Null)
}

fn snapshot(input: &Value) -> Value {
    let mut output = json!({
        "state": health(input), "queuedEvents": input.get("events"), "queuedBytes": input.get("bytes"),
    });
    let Some(counters) = input.get("counters").and_then(Value::as_object) else {
        return output;
    };
    if let Some(output) = output.as_object_mut() {
        output.extend(
            counters
                .iter()
                .filter(|(key, _)| key.as_str() != "requiredFailure")
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    output
}

fn count(input: &Value, field: &str) -> u64 {
    input.get(field).and_then(Value::as_u64).unwrap_or_default()
}
