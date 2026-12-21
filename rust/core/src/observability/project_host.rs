use super::{level, projection};
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Map, Value, json};

pub(super) fn project(operation: &str, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "projectTraceHost" => trace(host),
        "projectLogHost" => log(host),
        "projectMetricsHost" => metrics(host),
        _ => Err(Fault::invalid("Unknown observation projection operation")),
    }
}

fn read(host: &mut Host<'_>, section: &str, path: &str) -> Result<Value, Fault> {
    host(section, json!(path))
}

fn fields(host: &mut Host<'_>, section: &str, names: &[&str]) -> Result<Value, Fault> {
    let mut values = Map::new();
    for &name in names {
        let value = read(host, section, name)?;
        values.insert(name.into(), value);
    }
    Ok(Value::Object(values))
}

fn trace(host: &mut Host<'_>) -> Result<Value, Fault> {
    let name = read(host, "event", "name")?;
    if !projection::trace_included(name.as_str().unwrap_or_default()) {
        return Ok(Value::Null);
    }
    let data = fields(host, "data", &["status", "durationMs"])?;
    let correlation = fields(host, "correlation", &["traceId", "spanId", "parentSpanId"])?;
    let event = fields(host, "event", &["eventId", "phase"])?;
    Ok(projection::trace(&json!({
        "name": name, "data": data, "correlation": correlation,
        "eventId": event.get("eventId"), "phase": event.get("phase"),
    })))
}

fn log(host: &mut Host<'_>) -> Result<Value, Fault> {
    if read(host, "event", "name")? != "sdk.log" {
        return Ok(Value::Null);
    }
    read(host, "data", "level")?;
    let message = read(host, "data", "message")?;
    let fields_present = host("logFields", Value::Null)? == Value::Bool(true);
    let level = host("logLevel", Value::Null)?.as_str().and_then(level);
    if level.is_none() || !message.is_string() || !fields_present {
        return Ok(Value::Null);
    }
    let event_id = read(host, "event", "eventId")?;
    let trace = read(host, "correlation", "traceId")?;
    let span = read(host, "correlation", "spanId")?;
    Ok(json!({ "eventId": event_id, "message": message, "traceId": trace, "spanId": span }))
}

fn metrics(host: &mut Host<'_>) -> Result<Value, Fault> {
    let data = fields(
        host,
        "data",
        &["durationMs", "provider", "operation", "status", "executionMode"],
    )?;
    let report_present = host("captureReport", Value::Null)? == Value::Bool(true);
    let error = fields(host, "error", &["code"])?;
    let report = if report_present { report(host)? } else { Value::Null };
    let event = fields(host, "event", &["name", "phase"])?;
    let mut data = data.as_object().cloned().unwrap_or_default();
    data.insert("error".into(), error);
    data.insert("usageReport".into(), report);
    Ok(projection::metrics(
        &json!({ "name": event.get("name"), "phase": event.get("phase"), "data": data }),
    ))
}

fn report(host: &mut Host<'_>) -> Result<Value, Fault> {
    let coverage = read(host, "report", "coverage")?;
    let counters = [
        "inputTokens",
        "outputTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
        "reasoningTokens",
    ];
    let reported = fields(host, "reported", &counters)?;
    let estimated = fields(host, "estimated", &counters)?;
    Ok(json!({ "coverage": coverage, "reported": reported, "estimated": estimated }))
}
