use super::replay_action;
use crate::model::{ContentBlock, GenerateOptions, Message, ProtocolRequest, ToolChoice, ToolDefinition, WireError};
use crate::wire::codec::replay::Replay;
use crate::wire::codec::{copy_fields, invalid, js_string, list, parse_value, put, string, tag};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const ENDPOINT_PATH: &str = "/interactions";

pub fn default_dialect() -> Value {
    json!({ "store": false, "thinkingSummaries": "auto" })
}

pub(super) struct SerializationFailure {
    pub(super) error: WireError,
    pub(super) syntax_input: Option<String>,
}

impl From<WireError> for SerializationFailure {
    fn from(error: WireError) -> Self {
        Self {
            error,
            syntax_input: None,
        }
    }
}

/// Build the request as a JSON tree. For deeply nested tool input use [serialize_body].
pub fn serialize(request: &ProtocolRequest, dialect: &Value) -> Result<Value, WireError> {
    let mut replay = Replay::interactions();
    let body = build(request, dialect, &mut replay).map_err(|failure| failure.error)?;
    replay.plain(body)
}

/// Encode a complete HTTP body, preserving validated tool arguments beyond the tree depth limit.
pub fn serialize_body(request: &ProtocolRequest, dialect: &Value) -> Result<String, WireError> {
    encoded(request, dialect, |body| (body, false))
}

pub(crate) fn encoded(
    request: &ProtocolRequest,
    dialect: &Value,
    extend: impl FnOnce(Value) -> (Value, bool),
) -> Result<String, WireError> {
    let mut replay = Replay::interactions();
    let body = build(request, dialect, &mut replay).map_err(|failure| failure.error)?;
    let (body, overridden) = extend(body);
    replay.encode(body, false, overridden)
}

pub(super) fn serialize_with_diagnostics(
    request: &ProtocolRequest,
    dialect: &Value,
) -> Result<String, SerializationFailure> {
    let mut replay = Replay::interactions();
    let body = build(request, dialect, &mut replay)?;
    Ok(replay.encode(body, true, false)?)
}

fn build(request: &ProtocolRequest, dialect: &Value, replay: &mut Replay) -> Result<Value, SerializationFailure> {
    let options = &request.options;
    let system = system_instruction(options);
    let tools = options
        .tools
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(tool)
        .collect::<Result<Vec<_>, _>>()?;
    let input = input(options, replay)?;
    let mut wire = Map::new();
    wire.insert("model".into(), json!(options.model));
    wire.insert("input".into(), json!(input));
    if !system.is_empty() {
        wire.insert("system_instruction".into(), json!(system));
    }
    if !tools.is_empty() {
        wire.insert("tools".into(), json!(tools));
    }
    if let Some(format) = &options.output_format {
        let mut mapped = tag("text");
        if format.kind == "text" {
            mapped.insert("mime_type".into(), json!("text/plain"));
        } else {
            mapped.insert("mime_type".into(), json!("application/json"));
            put(&mut mapped, "schema", format.fields.get("schema"));
        }
        wire.insert("response_format".into(), Value::Object(mapped));
    }
    wire.insert("stream".into(), json!(true));
    put(&mut wire, "store", dialect.get("store"));
    wire.insert("generation_config".into(), generation_config(request, dialect));
    Ok(Value::Object(wire))
}

fn system_instruction(options: &GenerateOptions) -> String {
    options
        .system
        .iter()
        .filter_map(Value::as_str)
        .chain(
            options
                .messages
                .iter()
                .filter(|message| message.role == "system")
                .flat_map(|message| &message.content)
                .filter(|block| block.kind == "text")
                .filter_map(|block| block.fields.get("text").and_then(Value::as_str)),
        )
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn generation_config(request: &ProtocolRequest, dialect: &Value) -> Value {
    let options = &request.options;
    let mut config = Map::new();
    put(&mut config, "max_output_tokens", request.max_tokens.as_ref());
    copy_fields(
        &mut config,
        &options.extra,
        &[("temperature", "temperature"), ("topP", "top_p")],
    );
    if !list(options.extra.get("stop")).is_empty() {
        put(&mut config, "stop_sequences", options.extra.get("stop"));
    }
    if let Some(effort) = &options.reasoning_effort {
        config.insert("thinking_level".into(), json!(js_string(&effort.0)));
        put(&mut config, "thinking_summaries", dialect.get("thinkingSummaries"));
    }
    if let Some(choice) = &options.tool_choice {
        let value = match choice {
            ToolChoice::Mode(mode) => json!(if mode == "required" { "any" } else { mode }),
            ToolChoice::Named(tool) => {
                let native = tool.fields.get("type").and_then(Value::as_str) == Some("native");
                let name = if native && tool.name == "web-search" {
                    "google_search"
                } else {
                    &tool.name
                };
                json!({ "allowed_tools": { "mode": "any", "tools": [name] } })
            }
        };
        config.insert("tool_choice".into(), value);
    }
    Value::Object(config)
}

fn tool(tool: &ToolDefinition) -> Result<Value, WireError> {
    let fields = &tool.fields;
    if fields.get("type").and_then(Value::as_str) != Some("native") {
        let mut wire = tag("function");
        wire.insert("name".into(), json!(tool.name));
        copy_fields(
            &mut wire,
            fields,
            &[("description", "description"), ("parameters", "parameters")],
        );
        return Ok(Value::Object(wire));
    }
    if tool.name != "web-search" {
        return Err(invalid(
            "Gemini Interactions does not expose image generation as an SDK native tool",
        ));
    }
    if [
        "searchContextSize",
        "allowedDomains",
        "blockedDomains",
        "userLocation",
        "maxUses",
    ]
    .iter()
    .any(|key| fields.contains_key(*key))
        || list(fields.get("searchContentTypes"))
            .iter()
            .any(|item| item == "image")
    {
        return Err(invalid(
            "Gemini Interactions web search does not support SDK search filters or limits",
        ));
    }
    Ok(json!({ "type": "google_search", "search_types": ["web_search"] }))
}

fn input(options: &GenerateOptions, replay: &mut Replay) -> Result<Vec<Value>, SerializationFailure> {
    let names = options
        .messages
        .iter()
        .flat_map(|message| &message.content)
        .filter(|block| block.kind == "tool-call")
        .filter_map(|block| Some((block.fields.get("id")?.as_str()?, block.fields.get("name"))))
        .collect::<HashMap<_, _>>();
    let mut output = Vec::new();
    for message in options.messages.iter().filter(|message| message.role != "system") {
        append_message(&mut output, message, &names, replay)?;
    }
    Ok(output)
}

fn append_message(
    output: &mut Vec<Value>,
    message: &Message,
    names: &HashMap<&str, Option<&Value>>,
    replay: &mut Replay,
) -> Result<(), SerializationFailure> {
    let assistant = message.role == "assistant";
    let kind = if assistant { "model_output" } else { "user_input" };
    let mut content = Vec::new();
    for block in &message.content {
        let action = replay_action(assistant, &block.kind);
        if let Some(part) = content_of(action, &block.fields) {
            content.push(part);
        } else if assistant || action == 6 {
            flush(output, kind, &mut content);
            replay.emitted = output.len();
            output.extend(control(action, block, names, replay)?);
        }
    }
    flush(output, kind, &mut content);
    Ok(())
}

fn flush(output: &mut Vec<Value>, kind: &str, content: &mut Vec<Value>) {
    if !content.is_empty() {
        output.push(json!({ "type": kind, "content": std::mem::take(content) }));
    }
}

fn content_of(action: u32, fields: &Map<String, Value>) -> Option<Value> {
    match action {
        1 => Some(text_content(fields)),
        2 => Some(media_content("image", fields)),
        3 => Some(media_content("document", fields)),
        _ => None,
    }
}

fn text_content(fields: &Map<String, Value>) -> Value {
    let mut wire = tag("text");
    put(&mut wire, "text", fields.get("text"));
    let annotations = list(fields.get("annotations"))
        .iter()
        .filter_map(annotation)
        .collect::<Vec<_>>();
    if !annotations.is_empty() {
        wire.insert("annotations".into(), json!(annotations));
    }
    Value::Object(wire)
}

fn annotation(annotation: &Value) -> Option<Value> {
    if string(annotation, "type") != Some("url-citation") {
        return None;
    }
    let mut wire = tag("url_citation");
    copy_fields(
        &mut wire,
        annotation.as_object()?,
        &[
            ("url", "url"),
            ("title", "title"),
            ("startIndex", "start_index"),
            ("endIndex", "end_index"),
        ],
    );
    Some(Value::Object(wire))
}

fn media_content(kind: &str, fields: &Map<String, Value>) -> Value {
    let source = fields.get("source").unwrap_or(&Value::Null);
    let mut wire = tag(kind);
    if string(source, "kind") == Some("base64") {
        put(&mut wire, "data", source.get("data"));
        put(&mut wire, "mime_type", source.get("mediaType"));
    } else {
        let key = if string(source, "kind") == Some("url") {
            "url"
        } else {
            "fileId"
        };
        put(&mut wire, "uri", source.get(key));
        if kind == "document" {
            wire.insert("mime_type".into(), json!("application/pdf"));
        }
    }
    if kind == "image" {
        put(
            &mut wire,
            "resolution",
            fields
                .get("detail")
                .filter(|detail| matches!(detail.as_str(), Some("low" | "high"))),
        );
    }
    Value::Object(wire)
}

fn control(
    action: u32,
    block: &ContentBlock,
    names: &HashMap<&str, Option<&Value>>,
    replay: &mut Replay,
) -> Result<Option<Value>, SerializationFailure> {
    let fields = &block.fields;
    Ok(match action {
        4 => Some(thought(fields)),
        5 => {
            let mut wire = tag("function_call");
            copy_fields(&mut wire, fields, &[("id", "id"), ("name", "name")]);
            wire.insert(
                "arguments".into(),
                arguments(
                    fields.get("arguments").and_then(Value::as_str).unwrap_or_default(),
                    replay,
                )?,
            );
            Some(Value::Object(wire))
        }
        6 => Some(tool_result(fields, names)),
        _ => None,
    })
}

fn thought(fields: &Map<String, Value>) -> Value {
    let state = fields.get("providerState").unwrap_or(&Value::Null);
    let mut wire = tag("thought");
    put(
        &mut wire,
        "signature",
        state.get("signature").filter(|value| value.is_string()),
    );
    if let Some(summary) = state.get("summary").filter(|summary| summary.is_array()) {
        if !list(Some(summary)).is_empty() {
            put(&mut wire, "summary", Some(summary));
        }
    } else if let Some(text) = fields
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        wire.insert("summary".into(), json!([{ "type": "text", "text": text }]));
    }
    Value::Object(wire)
}

fn arguments(raw: &str, replay: &mut Replay) -> Result<Value, SerializationFailure> {
    if raw.is_empty() {
        return Ok(json!({}));
    }
    let error = || invalid("Gemini Interactions requires function-call arguments to be a JSON object");
    let value = match parse_value(raw) {
        Ok(value) => value,
        Err(_) if replay.capture(raw, true) => return Ok(Value::Null),
        Err(detail) => {
            return Err(SerializationFailure {
                error: error().with_cause("SyntaxError", detail),
                syntax_input: Some(raw.into()),
            });
        }
    };
    if !value.is_object() {
        return Err(error().into());
    }
    Ok(value)
}

fn tool_result(fields: &Map<String, Value>, names: &HashMap<&str, Option<&Value>>) -> Value {
    let content = list(fields.get("content"))
        .iter()
        .filter_map(|part| {
            let action = replay_action(false, string(part, "type")?);
            content_of(action, part.as_object()?)
        })
        .collect::<Vec<_>>();
    let mut wire = tag("function_result");
    put(&mut wire, "call_id", fields.get("toolCallId"));
    if let Some(Some(name)) = fields
        .get("toolCallId")
        .and_then(Value::as_str)
        .and_then(|id| names.get(id))
    {
        put(&mut wire, "name", Some(name));
    }
    wire.insert("result".into(), json!(content));
    put(&mut wire, "is_error", fields.get("isError"));
    Value::Object(wire)
}
