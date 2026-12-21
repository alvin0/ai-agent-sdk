mod projection;
mod slots;
pub use slots::SlotPlan;
mod text;
mod tools;

use super::input::{Incoming, Request};
use super::{MessageFlush, PROTOCOL_ID, WireError, enabled, invalid, nonempty};
use crate::model::{ContentBlock, GenerateOptions, Message, OutputFormat, ProtocolRequest};
use projection::{Json, Object, write_body};
use serde_json::Value;
use std::borrow::Cow;
use text::join_projected;

/// Encode a normalized generation request in the provider's key order.
pub fn serialize(request: &ProtocolRequest, dialect: &Value) -> Result<Value, WireError> {
    project(request, dialect, &[], request.options.messages.iter().map(View::Blocks)).map(Json::into_value)
}

pub(super) fn body(request: &Request, dialect: &Value, capacity: usize) -> Result<String, WireError> {
    let projected = project_input(request, dialect)?;
    Ok(write_body(&projected, capacity))
}

#[cfg(test)]
pub(super) use projection::timed_body;

fn project_input<'a>(request: &'a Request, dialect: &'a Value) -> Result<Json<'a>, WireError> {
    let entries = request.messages.iter().map(|entry| match entry {
        Incoming::Text {
            assistant,
            starts_turn,
            text,
        } => View::Text {
            assistant: *assistant,
            starts_turn: *starts_turn,
            text,
        },
        Incoming::Slot {
            assistant,
            starts_turn,
            index,
        } => View::Slot {
            assistant: *assistant,
            starts_turn: *starts_turn,
            index: *index,
        },
        Incoming::Blocks(message) => View::Blocks(message),
    });
    project(&request.metadata, dialect, &request.schemas, entries)
}

enum View<'a> {
    Text {
        assistant: bool,
        starts_turn: bool,
        text: &'a str,
    },
    Slot {
        assistant: bool,
        starts_turn: bool,
        index: usize,
    },
    Blocks(&'a Message),
}

fn project<'a>(
    request: &'a ProtocolRequest,
    dialect: &'a Value,
    schemas: &'a [Option<Box<serde_json::value::RawValue>>],
    entries: impl Clone + ExactSizeIterator<Item = View<'a>> + DoubleEndedIterator,
) -> Result<Json<'a>, WireError> {
    let options = &request.options;
    let messages = messages(options, dialect, entries);
    let format = response_format(
        options.output_format.as_ref(),
        dialect.get("structuredOutputs").unwrap_or(&Value::Null),
    )?;
    let mut body = Object::new();
    body.insert("model", Json::text(options.model.as_str()));
    body.insert("messages", Json::Array(messages));
    body.insert("stream", Json::Boolean(true));
    generation_fields(&mut body, request, dialect);
    tools::tool_fields(&mut body, options, dialect, schemas)?;
    if let Some(format) = format {
        body.insert("response_format", format);
    }
    body.put("prompt_cache_key", dialect.get("promptCacheKey"));
    Ok(Json::Object(body))
}

fn messages<'a>(
    options: &'a GenerateOptions,
    dialect: &'a Value,
    entries: impl Clone + ExactSizeIterator<Item = View<'a>> + DoubleEndedIterator,
) -> Vec<Json<'a>> {
    let mut messages = Vec::with_capacity(entries.len() + 1);
    let system = text::system(options, entries.clone());
    if !system.is_empty() {
        let mut lead = Object::new();
        lead.put("role", dialect.get("systemRole"));
        lead.insert("content", Json::text(system));
        messages.push(Json::Object(lead));
    }

    let turn_start = entries
        .clone()
        .rposition(|entry| match entry {
            View::Text { starts_turn, .. } | View::Slot { starts_turn, .. } => starts_turn,
            View::Blocks(message) => {
                user_turn(&message.role, message.extra.get("source").and_then(|s| s.get("kind")))
                    && message.content.iter().any(|block| block.kind != "tool-result")
            }
        })
        .map_or(0, |index| index + 1);
    let replay = dialect.get("reasoningReplay").unwrap_or(&Value::Null);
    let replay = match replay {
        Value::Bool(false) => None,
        value => Some(value.as_str().unwrap_or("auto")),
    };
    for (index, entry) in entries.enumerate() {
        let message = match entry {
            View::Slot { assistant, index, .. } => {
                messages.push(Json::TextSlot { assistant, index });
                continue;
            }
            View::Text { assistant, text, .. } => {
                messages.push(Json::TextMessage { assistant, text });
                continue;
            }
            View::Blocks(message) if message.role == "system" => continue,
            View::Blocks(message) => message,
        };
        let source = message.extra.get("source");
        let replay = replay.filter(|mode| {
            message.role == "assistant"
                && index >= turn_start
                && (*mode != "auto"
                    || source.is_some_and(|source| {
                        source.get("kind").and_then(Value::as_str) == Some("model")
                            && source.get("replayState").is_some()
                    }))
        });
        append_message(&mut messages, message, replay, &options.model);
    }
    messages
}

pub(super) fn user_turn(role: &str, source: Option<&Value>) -> bool {
    role == "user" && !matches!(source.and_then(Value::as_str), Some("app" | "tool"))
}

#[derive(Default)]
struct Group<'a> {
    parts: Vec<Part<'a>>,
    calls: Vec<Json<'a>>,
    field: Option<&'a str>,
    thoughts: Vec<&'a str>,
}

enum Part<'a> {
    Text(Option<&'a Value>),
    Image(Json<'a>),
}

impl<'a> Part<'a> {
    fn into_value(self) -> Json<'a> {
        match self {
            Self::Text(text) => {
                let mut part = Object::with("type", Json::text("text"));
                part.put("text", text);
                Json::Object(part)
            }
            Self::Image(image) => image,
        }
    }
}

impl<'a> Group<'a> {
    fn flush(&mut self, messages: &mut Vec<Json<'a>>, assistant: bool) {
        if self.parts.is_empty() && self.calls.is_empty() {
            return;
        }
        let group = std::mem::take(self);
        let text = || {
            join_projected(group.parts.iter().filter_map(|part| match part {
                Part::Text(text) => Some(*text),
                Part::Image(_) => None,
            }))
        };
        let mut kinds = super::Group {
            text: group.parts.iter().any(|part| matches!(part, Part::Text(_))),
            image: group.parts.iter().any(|part| matches!(part, Part::Image(_))),
            calls: !group.calls.is_empty(),
        };
        match kinds.flush(assistant) {
            MessageFlush::Assistant => {
                let mut message = Object::with("role", Json::text("assistant"));
                let mut content = text();
                match group.field {
                    Some("think-tag") => {
                        content = Cow::Owned(format!("<think>{}</think>\n\n{content}", group.thoughts.join("\n")))
                    }
                    Some(field) => {
                        message.insert(field, Json::text(group.thoughts.join("\n")));
                    }
                    None => {}
                }
                if !content.is_empty() {
                    message.insert("content", Json::Text(content));
                }
                if !group.calls.is_empty() {
                    message.insert("tool_calls", Json::Array(group.calls));
                }
                messages.push(Json::Object(message));
            }
            MessageFlush::UserParts => messages.push(user_message(Json::Array(
                group.parts.into_iter().map(Part::into_value).collect(),
            ))),
            MessageFlush::UserText => messages.push(user_message(Json::Text(text()))),
            MessageFlush::Continue | MessageFlush::Discard => {}
        }
    }
}

fn user_message(content: Json<'_>) -> Json<'_> {
    let mut message = Object::with("role", Json::text("user"));
    message.insert("content", content);
    Json::Object(message)
}

fn append_message<'a>(messages: &mut Vec<Json<'a>>, message: &'a Message, replay: Option<&'a str>, model: &str) {
    let assistant = message.role == "assistant";
    let mut group = Group::default();
    for block in &message.content {
        let fields = &block.fields;
        match block.kind.as_str() {
            "text" => group.parts.push(Part::Text(fields.get("text"))),
            "image" => group.parts.extend(image_part(block).map(Part::Image)),
            "tool-call" => {
                let mut call = Object::new();
                call.put("id", fields.get("id"));
                call.insert("type", Json::text("function"));
                let mut function = Object::new();
                function.put("name", fields.get("name"));
                function.insert(
                    "arguments",
                    Json::text(nonempty(fields.get("arguments")).unwrap_or("{}")),
                );
                call.insert("function", Json::Object(function));
                group.calls.push(Json::Object(call));
            }
            "tool-result" => {
                group.flush(messages, assistant);
                let mut result = Object::with("role", Json::text("tool"));
                result.put("tool_call_id", fields.get("toolCallId"));
                let texts = fields
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                    .map(|block| block.get("text"));
                result.insert("content", Json::Text(join_projected(texts)));
                messages.push(Json::Object(result));
            }
            "reasoning" => {
                if let Some(field) = replay.and_then(|mode| replay_field(mode, block, model))
                    && let Some(text) = nonempty(fields.get("text"))
                {
                    group.field.get_or_insert(field);
                    group.thoughts.push(text);
                }
            }
            _ => {}
        }
    }
    group.flush(messages, assistant);
}

fn replay_field<'a>(mode: &'a str, block: &'a ContentBlock, model: &str) -> Option<&'a str> {
    if mode != "auto" {
        return Some(mode);
    }
    let state = block.fields.get("providerState")?;
    if state.get("protocol").and_then(Value::as_str) != Some(PROTOCOL_ID)
        || state.get("model").and_then(Value::as_str) != Some(model)
    {
        return None;
    }
    state
        .get("field")
        .and_then(Value::as_str)
        .filter(|field| matches!(*field, "reasoning_content" | "reasoning" | "think-tag"))
}

fn image_part(block: &ContentBlock) -> Option<Json<'_>> {
    let source = block.fields.get("source")?;
    let mut image = Object::new();
    match source.get("kind").and_then(Value::as_str) {
        Some("file") => return None,
        Some("url") => image.put("url", source.get("url")),
        _ => {
            let field = |key| source.get(key).map_or_else(|| "undefined".into(), super::js_string);
            image.insert(
                "url",
                Json::text(format!("data:{};base64,{}", field("mediaType"), field("data"))),
            );
        }
    }
    if let Some(detail) = block
        .fields
        .get("detail")
        .and_then(Value::as_str)
        .filter(|detail| matches!(*detail, "auto" | "low" | "high"))
    {
        image.insert("detail", Json::text(detail));
    }
    Some(Json::tagged("image_url", image))
}

fn response_format<'a>(format: Option<&'a OutputFormat>, supported: &Value) -> Result<Option<Json<'a>>, WireError> {
    let Some(format) = format else { return Ok(None) };
    if supported == &Value::Bool(false) {
        return if format.kind == "json_schema" {
            Err(invalid(
                "This Chat Completions endpoint does not support structured output",
            ))
        } else {
            Ok(None)
        };
    }
    if format.kind == "text" {
        return Ok(Some(Json::field("type", Json::text("text"))));
    }
    if supported.as_str() == Some("json-object") {
        return Ok(Some(Json::field("type", Json::text("json_object"))));
    }
    let mut schema = Object::new();
    schema.put("name", format.fields.get("name"));
    schema.put("schema", format.fields.get("schema"));
    schema.insert("strict", Json::Boolean(true));
    Ok(Some(Json::tagged("json_schema", schema)))
}

fn generation_fields<'a>(body: &mut Object<'a>, request: &'a ProtocolRequest, dialect: &Value) {
    let options = &request.options;
    if enabled(dialect, "streamUsage") {
        body.insert("stream_options", Json::field("include_usage", Json::Boolean(true)));
    }
    let max_field = dialect.get("maxTokensField").unwrap_or(&Value::Null);
    if max_field != &Value::Bool(false) {
        body.put(
            dialect
                .get("maxTokensField")
                .map_or_else(|| "undefined".into(), super::js_string),
            request.max_tokens.as_ref(),
        );
    }
    if enabled(dialect, "sampling") {
        body.put("temperature", options.extra.get("temperature"));
        body.put("top_p", options.extra.get("topP"));
    }
    let stop = options
        .extra
        .get("stop")
        .filter(|stop| stop.as_array().is_some_and(|items| !items.is_empty()));
    if enabled(dialect, "stop") {
        body.put("stop", stop);
    }
    let format = dialect.get("reasoningFormat");
    if let Some(effort) = &options.reasoning_effort
        && format != Some(&Value::Bool(false))
    {
        if format.and_then(Value::as_str) != Some("openai") {
            let thinking = if effort.0.as_str() == Some("off") {
                "disabled"
            } else {
                "enabled"
            };
            body.insert("thinking", Json::field("type", Json::text(thinking)));
            if thinking == "disabled" {
                return;
            }
        }
        body.insert("reasoning_effort", Json::Borrowed(&effort.0));
    }
}
