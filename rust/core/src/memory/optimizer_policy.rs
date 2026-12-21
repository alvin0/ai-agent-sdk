use crate::{
    accounting::is_safe_integer,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::text_size,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "optimizerConfig" => config(host),
        "optimizerBegin" => begin(input, host),
        "optimizerMilestone" => milestone(input),
        "optimizerTargets" => Ok(targets(input)),
        "optimizerBalanced" => Ok(balanced(input)),
        _ => Err(Fault::new("TypeError", "Unknown context optimizer operation")),
    }
}

fn positive(value: &Value, name: &str) -> Result<f64, Fault> {
    value
        .as_f64()
        .filter(|value| *value >= 1.0 && is_safe_integer(*value))
        .ok_or_else(|| Fault::new("RangeError", format!("{name} must be a positive safe integer")))
}

fn config(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut config = Map::new();
    for (name, field, default) in [
        ("observationThresholdBytes", "threshold", 10 * 1024),
        ("summaryBytes", "summaryBytes", 1024),
        ("fullRequests", "fullRequests", 2),
        ("maxObservations", "maxObservations", 64),
        ("maxMilestones", "maxMilestones", 128),
        ("reductionThresholdBytes", "reductionThreshold", 4 * 1024),
    ] {
        let supplied = host(name, Value::Null)?;
        let value = if supplied.is_null() {
            f64::from(default)
        } else {
            positive(&supplied, name)?
        };
        if name == "summaryBytes" && value < 256.0 {
            return Err(Fault::new("RangeError", "summaryBytes must be at least 256"));
        }
        config.insert(field.into(), json!(value));
    }
    Ok(Value::Object(config))
}

fn begin(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.get("disposed").and_then(Value::as_bool) == Some(true) {
        return Ok(json!({ "kind": "disposed" }));
    }
    if input.get("active").and_then(Value::as_bool) == Some(true) {
        return Ok(reject(
            "Context optimizer already has a prepare in flight; use one controller per session.",
        ));
    }
    let identity = host("identity", Value::Null)?;
    if let Some(scope) = input.get("scope")
        && *scope != identity
    {
        return Ok(reject(
            "Context optimizer belongs to a different history; create a fresh controller after reset/resume.",
        ));
    }
    Ok(json!({ "kind": "begin", "scope": identity }))
}

fn reject(reason: &str) -> Value {
    json!({ "kind": "reject", "reason": reason })
}

fn milestone(input: &Value) -> Result<Value, Fault> {
    if input.get("disposed").and_then(Value::as_bool) == Some(true) {
        return Err(Fault::new("Error", "context optimizer is disposed"));
    }
    if input.get("size").and_then(Value::as_u64) >= input.get("max").and_then(Value::as_u64) {
        return Err(Fault::new("RangeError", "context optimizer milestone capacity reached"));
    }
    let details = input.get("milestone").unwrap_or(&Value::Null);
    let id = text(details, "id");
    let summary = text(details, "summary");
    if crate::provider_http::policy::js_trim(id).is_empty()
        || crate::provider_http::policy::js_trim(summary).is_empty()
        || input.get("duplicate").and_then(Value::as_bool) == Some(true)
    {
        return Err(Fault::new(
            "TypeError",
            "milestone requires a unique id and non-empty summary",
        ));
    }
    if text_size(id).1 > 128 || text_size(summary).1 > 8192 {
        return Err(Fault::new("RangeError", "milestone id/summary exceeds 128/8192 bytes"));
    }
    for name in ["throughSeq", "remainingTurns"] {
        positive(details.get(name).unwrap_or(&Value::Null), name)?;
    }
    if !details
        .get("compactionCost")
        .and_then(Value::as_f64)
        .is_some_and(|cost| cost >= 0.0)
        || details.get("historyTokenCost").and_then(Value::as_f64).unwrap_or(1.0) <= 0.0
        || details
            .get("historyTokenCost")
            .is_some_and(|cost| cost == &Value::Bool(false))
    {
        return Err(Fault::new(
            "RangeError",
            "milestone costs must be finite and non-negative; token cost must be positive",
        ));
    }
    Ok(Value::Null)
}

pub(super) fn targets(input: &Value) -> Value {
    let through = input.get("through").and_then(Value::as_u64).unwrap_or_default();
    let completed = input
        .get("completedThrough")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    if through > input.get("last").and_then(Value::as_u64).unwrap_or_default() {
        return Value::Null;
    }
    let visible = strings(input.get("visible"));
    let covered = strings(input.get("covered"));
    let mut chosen = Vec::new();
    for row in input
        .get("surface")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .skip(1)
    {
        let seq = row.get(0).and_then(Value::as_u64).unwrap_or_default();
        let Some(id) = row.get(1).and_then(Value::as_str) else {
            continue;
        };
        let app = row.get(2).and_then(Value::as_bool) == Some(true);
        if seq <= completed || seq > through || app || !visible.contains(id) {
            continue;
        }
        if covered.contains(id) {
            return Value::Null;
        }
        chosen.push(id);
    }
    if chosen.is_empty() { Value::Null } else { json!(chosen) }
}

fn balanced(input: &Value) -> Value {
    let calls = strings(input.get("calls"));
    let results = strings(input.get("results"));
    json!(calls == results)
}

fn strings(input: Option<&Value>) -> HashSet<&str> {
    input
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}
