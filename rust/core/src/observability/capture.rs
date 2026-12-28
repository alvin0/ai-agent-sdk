use super::bus::{health, receipt};
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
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

pub(super) fn rejected(id: &Value, reason: &str) -> Value {
    receipt(&json!({ "eventId": id, "status": "rejected", "boundary": "none", "reason": reason }))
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

pub(super) fn snapshot(input: &Value) -> Value {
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
