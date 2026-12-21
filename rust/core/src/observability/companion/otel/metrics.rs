use super::{Attributes, count, data, nonempty, put_string};
use crate::observation::{MAX_SAFE_INTEGER, string};
use serde_json::{Value, json};

const TOKEN_TYPES: [(&str, &str); 5] = [
    ("inputTokens", "input"),
    ("outputTokens", "output"),
    ("cacheReadTokens", "cache-read"),
    ("cacheWriteTokens", "cache-write"),
    ("reasoningTokens", "reasoning"),
];

pub(super) fn project(event: &Value) -> Value {
    let base = attributes(event);
    let mut records = Vec::new();
    let projected = crate::observability::metrics(event);
    for entry in projected.as_array().into_iter().flatten() {
        let mut attrs = base.clone();
        if let Some(attributes) = entry.get("attributes").and_then(Value::as_object) {
            attrs.extend(attributes.clone());
        }
        let value = entry.get("value").cloned().unwrap_or_default();
        match string(entry.get("name")) {
            "ai_agent_sdk.model.call.duration" => {
                records.push(record("sdkModelDuration", "record", value.clone(), &attrs));
                duration(&mut records, ("genAiClientDuration", "chat"), &value, &base);
            }
            "ai_agent_sdk.provider.attempt.duration" => {
                records.push(record("sdkProviderDuration", "record", value, &attrs))
            }
            "ai_agent_sdk.tool.call.duration" => {
                records.push(record("sdkToolDuration", "record", value.clone(), &attrs));
                duration(&mut records, ("genAiToolDuration", "execute_tool"), &value, &base);
            }
            "ai_agent_sdk.provider.retry" => records.push(record("sdkProviderRetry", "add", value, &attrs)),
            _ => {}
        }
    }
    if event.get("name").and_then(Value::as_str) == Some("sdk.agent.run")
        && event.get("phase").and_then(Value::as_str) == Some("end")
        && let Some(value) = data(event).get("durationMs")
    {
        duration(&mut records, ("genAiAgentDuration", "invoke_agent"), value, &base);
    }
    records.extend(usage(event));
    json!(records)
}

fn duration(records: &mut Vec<Value>, (sink, operation): (&str, &str), value: &Value, base: &Attributes) {
    if let Some(value) = value.as_f64().filter(|value| value.is_finite()) {
        let mut attrs = base.clone();
        put_string(&mut attrs, "gen_ai.operation.name", Some(operation));
        records.push(record(sink, "record", json!(value / 1000.0), &attrs));
    }
}

pub(super) fn usage(event: &Value) -> Vec<Value> {
    let mut records = Vec::new();
    if string(event.get("phase")) != "end" {
        return records;
    }
    let base = attributes(event);
    let data = data(event);
    match string(event.get("name")) {
        "sdk.model.call" => {
            let reported = reported(data);
            token_counters(&mut records, reported, "reported", &base);
            token_counters(&mut records, nested_usage(data, "estimated"), "estimated", &base);
            if let Some(coverage) =
                nonempty(data.get("coverage")).or_else(|| nonempty(child(data.get("usageReport"), "coverage")))
            {
                usage_coverage(&mut records, coverage, 1, &base);
            }
            semantic_usage(&mut records, reported, &base);
        }
        "sdk.agent.run" => {
            token_counters(&mut records, nested_usage(data, "estimated"), "estimated", &base);
            let coverage = child(data.get("usage"), "coverage");
            run_coverage(&mut records, coverage, &base);
        }
        _ => {}
    }
    records
}

fn run_coverage(records: &mut Vec<Value>, coverage: Option<&Value>, base: &Attributes) {
    for (state, label) in [
        ("complete", "complete"),
        ("partial", "partial"),
        ("estimated", "estimated"),
        ("missing", "missing"),
        ("notApplicable", "not-applicable"),
    ] {
        if let Some(value) = count(child(coverage, state)).filter(|value| *value > 0) {
            usage_coverage(records, label, value, base);
        }
    }
}

fn attributes(event: &Value) -> Attributes {
    let data = data(event);
    let mut attrs = Attributes::new();
    for (key, attr) in [
        ("provider", "gen_ai.provider.name"),
        ("operation", "ai_agent_sdk.operation"),
        ("status", "ai_agent_sdk.status"),
    ] {
        put_string(&mut attrs, attr, nonempty(data.get(key)));
    }
    put_string(&mut attrs, "error.type", nonempty(child(data.get("error"), "code")));
    attrs
}

fn child<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    value?.get(key)
}

fn nested_usage<'a>(data: &'a Value, name: &str) -> Option<&'a Value> {
    child(data.get("usageReport"), name)
        .filter(|value| value.is_object())
        .or_else(|| child(data.get("usage"), name).filter(|value| value.is_object()))
}

fn reported(data: &Value) -> Option<&Value> {
    data.get("reported")
        .filter(|value| value.is_object())
        .or_else(|| nested_usage(data, "reported"))
}

fn total_input(values: Option<&Value>) -> Option<u64> {
    let mut parts = ["inputTokens", "cacheReadTokens", "cacheWriteTokens"]
        .into_iter()
        .filter_map(|key| count(child(values, key)));
    let first = parts.next()?;
    let sum = first + parts.sum::<u64>();
    (sum <= MAX_SAFE_INTEGER).then_some(sum)
}

pub(super) fn span_usage(event: &Value, attrs: &mut Attributes) {
    let values = reported(data(event));
    for (value, attr) in [
        (total_input(values), "gen_ai.usage.input_tokens"),
        (count(child(values, "outputTokens")), "gen_ai.usage.output_tokens"),
        (
            count(child(values, "cacheReadTokens")),
            "gen_ai.usage.cache_read.input_tokens",
        ),
        (
            count(child(values, "cacheWriteTokens")),
            "gen_ai.usage.cache_write.input_tokens",
        ),
        (
            count(child(values, "reasoningTokens")),
            "gen_ai.usage.reasoning.output_tokens",
        ),
    ] {
        if let Some(value) = value {
            attrs.insert(attr.into(), json!(value));
        }
    }
}

fn record(sink: &str, method: &str, value: Value, attributes: &Attributes) -> Value {
    json!({ "sink": sink, "method": method, "value": value, "attributes": attributes })
}

fn token_counters(records: &mut Vec<Value>, values: Option<&Value>, source: &str, base: &Attributes) {
    for (key, token_type) in TOKEN_TYPES {
        if let Some(value) = count(child(values, key)) {
            let mut attrs = base.clone();
            put_string(&mut attrs, "ai_agent_sdk.token.type", Some(token_type));
            put_string(&mut attrs, "ai_agent_sdk.usage.source", Some(source));
            records.push(record("sdkTokenUsage", "add", json!(value), &attrs));
        }
    }
}

fn usage_coverage(records: &mut Vec<Value>, coverage: &str, value: u64, base: &Attributes) {
    let mut attrs = base.clone();
    put_string(&mut attrs, "ai_agent_sdk.usage.coverage", Some(coverage));
    records.push(record("sdkUsageCoverage", "add", json!(value), &attrs));
}

fn semantic_usage(records: &mut Vec<Value>, values: Option<&Value>, base: &Attributes) {
    for (name, value) in [
        ("input", total_input(values)),
        ("output", count(child(values, "outputTokens"))),
    ] {
        if let Some(value) = value {
            let mut attrs = base.clone();
            put_string(&mut attrs, "gen_ai.operation.name", Some("chat"));
            put_string(&mut attrs, "gen_ai.token.type", Some(name));
            put_string(&mut attrs, "ai_agent_sdk.usage.source", Some("reported"));
            records.push(record("genAiTokenUsage", "record", json!(value), &attrs));
        }
    }
}
