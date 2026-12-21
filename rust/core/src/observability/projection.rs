use super::level;
use serde_json::{Map, Value, json};

pub(super) fn trace_included(name: &str) -> bool {
    !matches!(name, "sdk.log" | "sdk.exporter.state" | "sdk.observer.failure")
}

pub fn trace(event: &Value) -> Value {
    if !trace_included(name(event)) {
        return Value::Null;
    }
    let mut result = Map::new();
    copy(&mut result, event, &["eventId", "name", "phase"]);
    copy(&mut result, correlation(event), &["traceId", "spanId", "parentSpanId"]);
    let data = data(event);
    copy_strings(&mut result, data, &["status"]);
    if let Some(duration) = number(data.get("durationMs")) {
        result.insert("durationMs".into(), duration.clone());
    }
    Value::Object(result)
}

pub fn log(event: &Value) -> Value {
    if name(event) != "sdk.log" {
        return Value::Null;
    }
    let data = data(event);
    if data.get("level").and_then(Value::as_str).and_then(level).is_none()
        || !data.get("message").is_some_and(Value::is_string)
        || !data.get("fields").is_some_and(Value::is_object)
    {
        return Value::Null;
    }
    let mut result = Map::new();
    copy(&mut result, event, &["eventId"]);
    copy(&mut result, data, &["level", "message", "fields"]);
    copy(&mut result, correlation(event), &["traceId", "spanId"]);
    Value::Object(result)
}

pub fn metrics(event: &Value) -> Value {
    let data = data(event);
    let mut output = Vec::new();
    let attributes = attributes(data);
    if event.get("phase").and_then(Value::as_str) == Some("end")
        && let Some(duration) = number(data.get("durationMs"))
        && let Some(metric) = duration_name(name(event))
    {
        output.push(record(metric, duration, &attributes));
    }
    if name(event) == "sdk.provider.retry.scheduled" {
        output.push(record("ai_agent_sdk.provider.retry", &json!(1), &attributes));
    }
    if let Some(report) = data.get("usageReport").filter(|report| report.is_object()) {
        usage(report, &attributes, &mut output);
    }
    Value::Array(output)
}

fn usage(report: &Value, attributes: &Map<String, Value>, output: &mut Vec<Value>) {
    if let Some(coverage) = report.get("coverage").filter(|coverage| coverage.is_string()) {
        let mut attributes = attributes.clone();
        attributes.insert("coverage".into(), coverage.clone());
        output.push(record("ai_agent_sdk.usage.coverage", &json!(1), &attributes));
    }
    for source in ["reported", "estimated"] {
        let Some(counters) = report.get(source) else { continue };
        for (key, token_type) in [
            ("inputTokens", "input"),
            ("outputTokens", "output"),
            ("cacheReadTokens", "cache-read"),
            ("cacheWriteTokens", "cache-write"),
            ("reasoningTokens", "reasoning"),
        ] {
            if let Some(value) = number(counters.get(key)) {
                let mut attributes = attributes.clone();
                attributes.insert("tokenType".into(), json!(token_type));
                attributes.insert("source".into(), json!(source));
                output.push(record("ai_agent_sdk.token.usage", value, &attributes));
            }
        }
    }
}

fn name(event: &Value) -> &str {
    event.get("name").and_then(Value::as_str).unwrap_or_default()
}

fn data(event: &Value) -> &Value {
    event.get("data").unwrap_or(&Value::Null)
}

fn correlation(event: &Value) -> &Value {
    event.get("correlation").unwrap_or(&Value::Null)
}

fn number(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| value.as_f64().is_some_and(f64::is_finite))
}

fn copy(output: &mut Map<String, Value>, input: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(value) = input.get(key) {
            output.insert((*key).into(), value.clone());
        }
    }
}

fn copy_strings(output: &mut Map<String, Value>, input: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(value) = input.get(key).filter(|value| value.is_string()) {
            output.insert((*key).into(), value.clone());
        }
    }
}

fn attributes(data: &Value) -> Map<String, Value> {
    let mut output = Map::new();
    copy_strings(&mut output, data, &["provider", "operation", "status"]);
    if let Some(code) = data
        .get("error")
        .and_then(|error| error.get("code"))
        .filter(|code| code.is_string())
    {
        output.insert("errorCode".into(), code.clone());
    }
    copy_strings(&mut output, data, &["executionMode"]);
    output
}

fn record(name: &str, value: &Value, attributes: &Map<String, Value>) -> Value {
    json!({ "name": name, "value": value, "attributes": attributes })
}

fn duration_name(name: &str) -> Option<&'static str> {
    match name {
        "sdk.model.call" => Some("ai_agent_sdk.model.call.duration"),
        "sdk.provider.attempt" => Some("ai_agent_sdk.provider.attempt.duration"),
        "sdk.tool.call" => Some("ai_agent_sdk.tool.call.duration"),
        _ => None,
    }
}
