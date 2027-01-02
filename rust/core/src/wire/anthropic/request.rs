use super::{AnthropicRequest, anthropic_thinking_budget};
use crate::model::{GenerateOptions, ProtocolRequest, ToolChoice, ToolDefinition, WireError};
use crate::wire::codec::{copy_fields, invalid, js_string, list, number, put, string, tag};
use serde_json::{Map, Value, json};

mod content;

use crate::wire::codec::replay::Replay;
pub use crate::wire::protocol_constants::{ANTHROPIC_MAX_TOKENS as DEFAULT_MAX_TOKENS, ANTHROPIC_VERSION as VERSION};

pub const ENDPOINT_PATH: &str = "/v1/messages";

/// Standard thinking budgets, in tokens, keyed by effort. No budget is used for off.
pub const DEFAULT_THINKING_BUDGETS: [(&str, u32); 4] = [("off", 0), ("low", 2048), ("medium", 8192), ("high", 24576)];

pub fn default_dialect() -> Value {
    let budgets: Map<String, Value> = DEFAULT_THINKING_BUDGETS
        .into_iter()
        .map(|(key, value)| (key.into(), Value::from(value)))
        .collect();
    json!({
        "reasoningFormat": "output-config",
        "budgets": budgets,
        "version": VERSION,
        "beta": [],
        "promptCaching": false,
    })
}

pub fn headers(dialect: &Value) -> Value {
    let mut headers = Map::new();
    put(&mut headers, "anthropic-version", dialect.get("version"));
    let beta = list(dialect.get("beta"));
    if !beta.is_empty() {
        headers.insert(
            "anthropic-beta".into(),
            json!(beta.iter().map(join_part).collect::<Vec<_>>().join(",")),
        );
    }
    Value::Object(headers)
}

/// Build a request tree using the dialect defaults for omitted options.
/// Returns an error if valid tool input exceeds the JSON tree depth limit.
/// Use [serialize_body] to send those arguments without constructing a deep tree.
pub fn serialize(request: &ProtocolRequest, dialect: &Value) -> Result<Value, WireError> {
    let mut replay = Replay::messages();
    let body = build(request, dialect, &mut replay)?;
    replay.plain(body)
}

/// Serialize the request directly to the HTTP body, preserving deeply nested tool input.
/// Uses the same defaults as [serialize] for omitted model options.
pub fn serialize_body(request: &ProtocolRequest, dialect: &Value) -> Result<String, WireError> {
    encoded(request, dialect, false, |body| (body, false))
}

/// Encode exactly one request, preserving replay arguments as validated tokens
/// beyond the tree parser's depth limit. The host can extend the outer fields.
pub(crate) fn encoded(
    request: &ProtocolRequest,
    dialect: &Value,
    envelope: bool,
    extend: impl FnOnce(Value) -> (Value, bool),
) -> Result<String, WireError> {
    let mut replay = Replay::messages();
    let body = build(request, dialect, &mut replay)?;
    let (body, overridden) = extend(body);
    replay.encode(body, envelope, overridden)
}

fn build(request: &ProtocolRequest, dialect: &Value, replay: &mut Replay) -> Result<Value, WireError> {
    let call = &request.options;
    let cache = cache_control(dialect);
    let system = system(call, cache.as_ref());
    let tools = tools(call, cache.as_ref())?;
    let max_tokens = request
        .max_tokens
        .as_ref()
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(|| json!(DEFAULT_MAX_TOKENS));
    let messages = messages(call, cache.as_ref(), replay)?;
    let mut body = json!({ "model": call.model, "max_tokens": max_tokens, "messages": messages });
    let Some(fields) = body.as_object_mut() else {
        return Ok(body);
    };
    put(fields, "system", system.as_ref());
    put(fields, "tools", tools.as_ref());
    if let Some(choice) = &call.tool_choice {
        fields.insert("tool_choice".into(), tool_choice(choice));
    }
    copy_fields(
        fields,
        &call.extra,
        &[("temperature", "temperature"), ("topP", "top_p")],
    );
    if !list(call.extra.get("stop")).is_empty() {
        put(fields, "stop_sequences", call.extra.get("stop"));
    }
    reasoning(fields, call, dialect, &max_tokens);
    fields.insert("stream".into(), json!(true));
    Ok(body)
}

fn cache_control(dialect: &Value) -> Option<Value> {
    (dialect.get("promptCaching") == Some(&Value::Bool(true))).then(|| {
        let mut control = tag("ephemeral");
        put(&mut control, "ttl", dialect.get("promptCachingTtl"));
        Value::Object(control)
    })
}

fn system(call: &GenerateOptions, cache: Option<&Value>) -> Option<Value> {
    let text = call
        .system
        .iter()
        .map(join_part)
        .chain(
            call.messages
                .iter()
                .filter(|message| message.role == "system")
                .flat_map(|message| &message.content)
                .filter(|block| block.kind == "text")
                .map(|block| block.fields.get("text").map_or_else(String::new, join_part)),
        )
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.is_empty() {
        return None;
    }
    Some(cache.map_or_else(
        || json!(&text),
        |cache| json!([{ "type": "text", "text": &text, "cache_control": cache }]),
    ))
}

fn join_part(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        js_string(value)
    }
}

fn messages(call: &GenerateOptions, cache: Option<&Value>, replay: &mut Replay) -> Result<Vec<Value>, WireError> {
    let mut plan = AnthropicRequest::default();
    let mut groups: Vec<(&str, Vec<Value>)> = Vec::new();
    for message in call.messages.iter().filter(|message| message.role != "system") {
        let mut blocks = Vec::new();
        for block in &message.content {
            let before = blocks.len();
            content::append(&mut blocks, &block.kind, &block.fields, replay)?;
            replay.emitted += blocks.len() - before;
        }
        if blocks.is_empty() {
            continue;
        }
        let assistant = message.role == "assistant";
        if plan.accept(if assistant { 1 } else { 2 }) {
            groups.push((if assistant { "assistant" } else { "user" }, blocks));
        } else if let Some((_, previous)) = groups.last_mut() {
            previous.append(&mut blocks);
        }
    }
    if let Some(cache) = cache
        && let Some(group) = plan.cache_group().and_then(|group| groups.get_mut(group as usize))
        && let Some(block) = group.1.last_mut().and_then(Value::as_object_mut)
    {
        put(block, "cache_control", Some(cache));
    }
    Ok(groups
        .into_iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect())
}

fn tools(call: &GenerateOptions, cache: Option<&Value>) -> Result<Option<Value>, WireError> {
    let Some(tools) = call.tools.as_ref().filter(|tools| !tools.is_empty()) else {
        return Ok(None);
    };
    let mut wire = tools.iter().map(tool).collect::<Result<Vec<_>, _>>()?;
    if let Some(last) = wire.last_mut().and_then(Value::as_object_mut) {
        put(last, "cache_control", cache);
    }
    Ok(Some(Value::Array(wire)))
}

fn tool(tool: &ToolDefinition) -> Result<Value, WireError> {
    let fields = &tool.fields;
    if fields.get("type").and_then(Value::as_str) != Some("native") {
        let mut wire = Map::new();
        wire.insert("name".into(), json!(tool.name));
        copy_fields(
            &mut wire,
            fields,
            &[("description", "description"), ("parameters", "input_schema")],
        );
        return Ok(Value::Object(wire));
    }
    if tool.name != "web-search" {
        return Err(invalid(format!(
            "Anthropic does not support the provider-native tool '{}'",
            tool.name
        )));
    }
    if list(fields.get("searchContentTypes"))
        .iter()
        .any(|item| item == "image")
    {
        return Err(invalid("Anthropic web search does not return images"));
    }
    if fields.contains_key("allowedDomains") && fields.contains_key("blockedDomains") {
        return Err(invalid(
            "Anthropic web search accepts allowedDomains or blockedDomains, not both",
        ));
    }
    let mut wire = tag("web_search_20250305");
    wire.insert("name".into(), json!("web_search"));
    copy_fields(
        &mut wire,
        fields,
        &[
            ("maxUses", "max_uses"),
            ("allowedDomains", "allowed_domains"),
            ("blockedDomains", "blocked_domains"),
        ],
    );
    if fields.contains_key("userLocation") {
        let mut location = tag("approximate");
        if let Some(user_location) = fields.get("userLocation").and_then(Value::as_object) {
            location.extend(user_location.clone());
        }
        wire.insert("user_location".into(), Value::Object(location));
    }
    Ok(Value::Object(wire))
}

fn tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Mode(mode) => json!({ "type": if mode == "required" { "any" } else { mode.as_str() } }),
        ToolChoice::Named(tool) => {
            let name = if tool.fields.get("type").and_then(Value::as_str) == Some("native") {
                tool.name.replace('-', "_")
            } else {
                tool.name.clone()
            };
            json!({ "type": "tool", "name": name })
        }
    }
}

fn reasoning(fields: &mut Map<String, Value>, call: &GenerateOptions, dialect: &Value, max_tokens: &Value) {
    let effort = call.reasoning_effort.as_ref().map(|effort| js_string(&effort.0));
    let format = string(dialect, "reasoningFormat").unwrap_or("output-config");
    let thinking = if format == "thinking-budget" {
        effort
            .as_deref()
            .map(|effort| thinking_budget(dialect, effort, max_tokens))
    } else {
        dialect
            .get("thinking")
            .map(|mode| json!({ "type": if mode == "adaptive" { "adaptive" } else { "disabled" } }))
    };
    put(fields, "thinking", thinking.as_ref());
    let mut output = Map::new();
    if let Some(format) = call.output_format.as_ref().filter(|format| format.kind != "text") {
        let mut wire = tag("json_schema");
        put(&mut wire, "schema", format.fields.get("schema"));
        output.insert("format".into(), Value::Object(wire));
    }
    if format == "output-config"
        && let Some(effort) = effort
    {
        output.insert("effort".into(), json!(effort));
    }
    if !output.is_empty() {
        fields.insert("output_config".into(), Value::Object(output));
    }
}

fn thinking_budget(dialect: &Value, effort: &str, max_tokens: &Value) -> Value {
    let Some(requested) = dialect.get("budgets").and_then(|budgets| budgets.get(effort)) else {
        return json!({ "type": "disabled" });
    };
    let budget = anthropic_thinking_budget(number(requested), number(max_tokens));
    if budget < 1024.0 {
        json!({ "type": "disabled" })
    } else {
        json!({ "type": "enabled", "budget_tokens": budget })
    }
}
