use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};

pub(super) fn event(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let level = input.get("level");
    let message = input
        .get("message")
        .filter(|value| value.is_string())
        .ok_or_else(|| Fault::invalid("logger message must be a string"))?;
    let minimum = host("minimum", Value::Null)?;
    let priority = super::logger_priority(&json!([level, minimum]));
    if priority.is_null() {
        return Ok(Value::Null);
    }
    let id = host("id", Value::Null)?;
    let sequence = host("sequence", Value::Null)?;
    let time = host("timestamp", Value::Null)?;
    let elapsed = host("monotonic", Value::Null)?;
    let data = json!({"level":level,"message":message});
    Ok(envelope(data, priority, [id, sequence, time, elapsed]))
}

pub(super) fn envelope(data: Value, priority: Value, [id, sequence, time, elapsed]: [Value; 4]) -> Value {
    json!({ "schemaVersion": 1, "name": "sdk.log", "phase": "point", "priority": priority,
        "occurredAt": time, "monotonicMs": elapsed, "eventId": id, "sequence": sequence,
        "data": data })
}

pub(super) fn correlation(host: &mut Host<'_>) -> Result<Value, Fault> {
    for field in ["traceId", "spanId", "parentSpanId", "runId"] {
        if host("present", json!(field))? != Value::Bool(true) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}
