use super::validation::{OPTIONAL_CORRELATION, valid_id};
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Map, Value, json};

pub(super) fn snapshot(host: &mut Host<'_>) -> Result<Value, Fault> {
    if host("hasCorrelation", Value::Null)? != Value::Bool(true) {
        return Ok(Value::Null);
    }
    let trace = read(host, "traceId")?;
    let span = read(host, "spanId")?;
    let parent = read(host, "parentSpanId")?;
    let run = read(host, "runId")?;
    if !valid_id(&trace, 32) || !valid_id(&span, 16) || !(parent.is_null() || valid_id(&parent, 16)) || !nonempty(&run)
    {
        return Ok(Value::Null);
    }
    let mut correlation = Map::from_iter([
        ("traceId".into(), trace.clone()),
        ("spanId".into(), span.clone()),
        ("parentSpanId".into(), parent),
        ("runId".into(), run),
    ]);
    for field in OPTIONAL_CORRELATION {
        let value = read(host, field)?;
        if value.is_null() {
            continue;
        }
        if !nonempty(&value) {
            return Ok(Value::Null);
        }
        correlation.insert(field.into(), value);
    }
    let header = host("traceparent", Value::Null)?;
    let has_end = host("hasEnd", Value::Null)?;
    if has_end != Value::Bool(true) || !super::validation::traceparent_matches(&json!([header, trace, span])) {
        return Ok(Value::Null);
    }
    Ok(json!({ "correlation": correlation, "traceparent": header }))
}

pub(super) fn correlation(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut trace = host("parentTraceId", Value::Null)?;
    if trace.is_null() {
        trace = host("newTraceId", Value::Null)?;
    }
    let span = host("newSpanId", Value::Null)?;
    let parent = host("parentSpanId", Value::Null)?;
    let run = host("runId", Value::Null)?;
    Ok(json!({ "traceId": trace, "spanId": span, "parentSpanId": parent, "runId": run }))
}

fn read(host: &mut Host<'_>, field: &str) -> Result<Value, Fault> {
    host("field", json!(field))
}

fn nonempty(value: &Value) -> bool {
    value.as_str().is_some_and(|value| !value.is_empty())
}
