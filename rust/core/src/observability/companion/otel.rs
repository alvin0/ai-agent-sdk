mod metrics;

use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::{MAX_SAFE_INTEGER, string};
use serde_json::{Map, Value, json};

pub(crate) const MAX_DIAGNOSTICS: u32 = 100;

pub(crate) fn diagnostic_message(code: Option<&str>) -> &'static str {
    if code == Some("OTEL_PROVIDER_UNCONFIGURED") {
        "OpenTelemetry tracer provider is unconfigured or returned an invalid context"
    } else {
        "OpenTelemetry bridge API call failed"
    }
}

pub(crate) fn completion_code(success: bool) -> u8 {
    if success { 1 } else { 2 }
}

type Attributes = Map<String, Value>;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "otel.diagnosticLimit" => json!(MAX_DIAGNOSTICS),
        "otel.diagnosticMessage" => json!(diagnostic_message(input.as_str())),
        "otel.completionCode" => json!(completion_code(input == "success")),
        "otel.initial" => initial(input),
        "otel.status" => json!(status(data(input))),
        "otel.span" => span(input, host)?,
        "otel.usage" => json!(metrics::usage(input)),
        "otel.metrics" => metrics::project(input),
        "otel.log" => log(input),
        "otel.traceparent" => json!(format!(
            "00-{}-{}-{:02x}",
            string(input.get("traceId")),
            string(input.get("spanId")),
            input.get("traceFlags").and_then(Value::as_u64).unwrap_or_default() & 0xff
        )),
        "otel.effect" => return host(string(input.get("effect")), Value::Null),
        _ => return Err(Fault::invalid("unknown OpenTelemetry policy operation")),
    })
}

pub(super) fn kind(name: &str) -> super::trace::SpanKind {
    if matches!(name, "sdk.model.call" | "sdk.provider.attempt") {
        super::trace::SpanKind::Client
    } else {
        super::trace::SpanKind::Internal
    }
}

fn initial(input: &Value) -> Value {
    let name = string(input.get("name"));
    let operation = match name {
        "sdk.agent.run" => Some("invoke_agent"),
        "sdk.model.call" => Some("chat"),
        "sdk.tool.call" => Some("execute_tool"),
        _ => None,
    };
    let mut attributes = Attributes::new();
    attributes.insert("ai_agent_sdk.operation.name".into(), json!(name));
    copy(&mut attributes, "ai_agent_sdk.run.id", input.get("runId"));
    if let Some(operation) = operation {
        attributes.insert("gen_ai.operation.name".into(), json!(operation));
    }
    let kind = kind(name).code();
    json!({ "name": operation.unwrap_or(name), "kind": kind, "attributes": attributes })
}

fn status(data: &Value) -> Attributes {
    let status = nonempty(data.get("status"));
    let error = data.get("error").unwrap_or(&Value::Null);
    let error_type = nonempty(error.get("code"))
        .or_else(|| nonempty(error.get("type")))
        .or(status.filter(|status| *status != "success"));
    let mut attributes = Attributes::new();
    put_string(&mut attributes, "ai_agent_sdk.operation.status", status);
    put_string(&mut attributes, "error.type", error_type);
    attributes
}

fn span(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let event = input.get("event").unwrap_or(&Value::Null);
    let correlation = event.get("correlation").unwrap_or(&Value::Null);
    let data = data(event);
    let mut attributes = status(data);
    copy(&mut attributes, "ai_agent_sdk.event.id", event.get("eventId"));
    copy(&mut attributes, "ai_agent_sdk.event.sequence", event.get("sequence"));
    copy(
        &mut attributes,
        "gen_ai.conversation.id",
        correlation.get("conversationId"),
    );

    let name = match string(event.get("name")) {
        "sdk.agent.run" => {
            put_string(&mut attributes, "gen_ai.agent.id", nonempty(data.get("agentId")));
            Some("invoke_agent".into())
        }
        "sdk.model.call" => model_span(event, input, &mut attributes, host)?,
        "sdk.provider.attempt" => {
            provider_span(data, &mut attributes, host)?;
            None
        }
        "sdk.tool.call" => tool_span(data, correlation, &mut attributes),
        _ => None,
    };
    let mut result = Map::new();
    if let Some(name) = name {
        result.insert("name".into(), json!(name));
    }
    result.insert("attributes".into(), json!(attributes));
    Ok(Value::Object(result))
}

fn model_span(
    event: &Value,
    input: &Value,
    attributes: &mut Attributes,
    host: &mut Host<'_>,
) -> Result<Option<String>, Fault> {
    let data = data(event);
    let phase = string(event.get("phase"));
    let model = nonempty(data.get("model"));
    put_string(attributes, "gen_ai.provider.name", nonempty(data.get("provider")));
    put_string(
        attributes,
        if phase == "start" {
            "gen_ai.request.model"
        } else {
            "gen_ai.response.model"
        },
        model,
    );
    if input.get("allowContent") == Some(&Value::Bool(true)) {
        content(attributes, host)?;
    }
    if phase == "end" {
        metrics::span_usage(event, attributes);
    }
    Ok(model.map(|model| format!("chat {model}")))
}

fn content(attributes: &mut Attributes, host: &mut Host<'_>) -> Result<(), Fault> {
    for (attribute, keys) in [
        ("gen_ai.input.messages", &["inputMessages", "prompt"][..]),
        (
            "gen_ai.output.messages",
            &["outputMessages", "completion", "response"][..],
        ),
    ] {
        let rendered = render_content(keys, host)?;
        copy(attributes, attribute, rendered.get("value"));
    }
    Ok(())
}

fn render_content(keys: &[&str], host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut keys = keys.iter().peekable();
    while let Some(key) = keys.next() {
        let rendered = host("render", json!({ "key": key, "last": keys.peek().is_none() }))?;
        if rendered.is_object() {
            return Ok(rendered);
        }
    }
    Ok(Value::Null)
}

fn provider_span(data: &Value, attributes: &mut Attributes, host: &mut Host<'_>) -> Result<(), Fault> {
    for (key, attr) in [
        ("provider", "gen_ai.provider.name"),
        ("model", "gen_ai.request.model"),
        ("method", "http.request.method"),
    ] {
        put_string(attributes, attr, nonempty(data.get(key)));
    }
    if let Some(status) = count(data.get("httpStatus")) {
        attributes.insert("http.response.status_code".into(), json!(status));
    }
    if let Some(origin) = nonempty(data.get("origin")) {
        let url = host("url", json!(origin))?;
        copy(attributes, "server.address", url.get("hostname"));
        copy(attributes, "url.scheme", url.get("scheme"));
        copy(attributes, "server.port", url.get("port"));
    }
    Ok(())
}

fn tool_span(data: &Value, correlation: &Value, attributes: &mut Attributes) -> Option<String> {
    let tool = nonempty(data.get("toolName")).or_else(|| {
        nonempty(data.get("name")).map(|name| {
            name.strip_prefix("execute_tool")
                .filter(|rest| rest.chars().next().is_some_and(js_whitespace))
                .map_or(name, |rest| rest.trim_start_matches(js_whitespace))
        })
    });
    put_string(attributes, "gen_ai.tool.name", tool);
    copy(attributes, "gen_ai.tool.call.id", correlation.get("toolCallId"));
    tool.map(|tool| format!("execute_tool {tool}"))
}

fn log(event: &Value) -> Value {
    let log = super::super::log(event);
    let Some(level) = super::super::level(string(log.get("level"))) else {
        return Value::Null;
    };
    let mut attributes = log
        .get("fields")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    copy(&mut attributes, "ai_agent_sdk.event.id", log.get("eventId"));
    copy(
        &mut attributes,
        "ai_agent_sdk.run.id",
        event.get("correlation").and_then(|value| value.get("runId")),
    );
    json!({
        "eventName": "ai_agent_sdk.log", "severityNumber": level * 4 + 1,
        "severityText": string(log.get("level")).to_ascii_uppercase(),
        "body": log.get("message"), "attributes": attributes,
    })
}

fn data(event: &Value) -> &Value {
    event.get("data").unwrap_or(&Value::Null)
}

fn nonempty(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|value| !value.is_empty())
}

fn count(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    value
        .as_u64()
        .or_else(|| {
            let number = value.as_f64()?;
            if number.fract() == 0.0 && number >= 0.0 {
                format!("{number:.0}").parse().ok()
            } else {
                None
            }
        })
        .filter(|value| *value <= MAX_SAFE_INTEGER)
}

fn copy(output: &mut Attributes, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        output.insert(key.into(), value.clone());
    }
}

fn put_string(output: &mut Attributes, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        output.insert(key.into(), json!(value));
    }
}

fn js_whitespace(character: char) -> bool {
    crate::provider_http::policy::js_trim(character.encode_utf8(&mut [0; 4])).is_empty()
}
