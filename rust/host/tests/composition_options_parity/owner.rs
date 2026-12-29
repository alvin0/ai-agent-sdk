//! Replay descriptor-free owner fixtures through the binding's preflight packets.
use super::{Value, dispatch, json};

fn plan(operation: &str, facts: &Value) -> Result<Value, Value> {
    dispatch(operation, facts, &mut |name, _| Err(json!({"unexpected": name})))
}

fn keys(fields: &Value, observation: bool) -> Result<(), Value> {
    let names = fields.as_object().ok_or(Value::Null)?.keys().collect::<Vec<_>>();
    plan("runtimeKeys", &json!({"keys":names, "observation":observation}))?;
    Ok(())
}

/// Fixture fields are ordinary JSON values, so the host can retain them in place.
pub(super) fn capture(mut input: Value) -> Result<Value, Value> {
    keys(&input, false)?;
    let mut observation = input.get("observability").cloned().unwrap_or_else(|| json!({}));
    keys(&observation, true)?;
    plan("runtimeDelivery", &observation)?;
    for field in [
        "maxQueueEvents",
        "maxQueueBytes",
        "maxBatchEvents",
        "maxBatchBytes",
        "flushTimeoutMs",
        "shutdownTimeoutMs",
    ] {
        if let Some(value) = observation.get(field) {
            plan("runtimeBound", value)?;
        }
    }
    let defaults = plan("runtimeStart", &Value::Null)?;
    let fields = input.as_object_mut().ok_or(Value::Null)?;
    for name in [
        "closeTimeoutMs",
        "startupTimeoutMs",
        "diagnosticMaxEvents",
        "diagnosticMaxBytes",
    ] {
        if let Some(value) = fields.get(name) {
            plan("runtimeBound", value)?;
        } else if let Some(default) = defaults.get(name) {
            fields.insert(name.into(), default.clone());
        }
    }
    let policy = observation.as_object_mut().ok_or(Value::Null)?;
    if policy.get("mode").is_none_or(Value::is_null) {
        policy.insert("mode".into(), defaults.get("mode").cloned().ok_or(Value::Null)?);
    }
    policy.entry("exporters").or_insert_with(|| json!([]));
    fields.insert("observability".into(), observation);
    Ok(input)
}
