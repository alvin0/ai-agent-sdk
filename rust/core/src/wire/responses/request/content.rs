use super::super::{js_string, list, put, replay_content, replay_summary, string};
use crate::model::{ContentBlock, GenerateOptions, Message};
use serde_json::{Map, Value, json};

pub(super) fn inputs(options: &GenerateOptions, message_phase: bool) -> (String, Vec<Value>) {
    let mut instructions = Vec::new();
    if let Some(system) = &options.system {
        instructions.push(if system.is_null() {
            String::new()
        } else {
            js_string(system)
        });
    }
    let mut input = Vec::new();
    for message in &options.messages {
        if message.role == "system" {
            instructions.extend(
                message
                    .content
                    .iter()
                    .filter(|block| block.kind == "text")
                    .map(|block| {
                        block
                            .fields
                            .get("text")
                            .filter(|value| !value.is_null())
                            .map_or_else(String::new, js_string)
                    }),
            );
        } else {
            append_message(message, &mut input, message_phase);
        }
    }
    (instructions.join("\n\n"), input)
}

fn append_message(message: &Message, input: &mut Vec<Value>, message_phase: bool) {
    let assistant = message.role == "assistant";
    let mut parts = Vec::new();
    let mut phase = None;
    for block in &message.content {
        if let Some(part) = content_part(&block.kind, &block.fields, assistant) {
            let current = block.fields.get("phase").filter(|_| block.kind == "text");
            if phase.is_some() && current.is_some() && phase != current {
                flush(input, &mut parts, assistant, message_phase.then_some(phase).flatten());
            }
            phase = current.or(phase);
            parts.push(part);
        } else if matches!(
            block.kind.as_str(),
            "reasoning" | "tool-call" | "tool-result" | "native-tool-call"
        ) {
            flush(input, &mut parts, assistant, message_phase.then_some(phase).flatten());
            phase = None;
            input.extend(control_item(block));
        }
    }
    flush(input, &mut parts, assistant, message_phase.then_some(phase).flatten());
}

fn flush(input: &mut Vec<Value>, parts: &mut Vec<Value>, assistant: bool, phase: Option<&Value>) {
    if parts.is_empty() {
        return;
    }
    let role = if assistant { "assistant" } else { "user" };
    let mut item = json!({ "type": "message", "role": role, "content": core::mem::take(parts) });
    if let (true, Some(phase), Some(fields)) = (assistant, phase, item.as_object_mut()) {
        let phase = if phase.as_str() == Some("final-answer") {
            json!("final_answer")
        } else {
            phase.clone()
        };
        fields.insert("phase".into(), phase);
    }
    input.push(item);
}

fn content_part(kind: &str, fields: &Map<String, Value>, assistant: bool) -> Option<Value> {
    match kind {
        "text" => {
            let mut part = Map::new();
            part.insert(
                "type".into(),
                json!(if assistant { "output_text" } else { "input_text" }),
            );
            put(&mut part, "text", fields.get("text"));
            if let Some(annotations) = fields.get("annotations").filter(|_| assistant) {
                part.insert(
                    "annotations".into(),
                    Value::Array(list(Some(annotations)).iter().filter_map(citation).collect()),
                );
            }
            Some(Value::Object(part))
        }
        "image" => Some(image(fields)),
        "document" => Some(document(fields)),
        _ => None,
    }
}

fn citation(annotation: &Value) -> Option<Value> {
    if string(annotation, "type") != Some("url-citation") {
        return None;
    }
    let mut mapped = Map::new();
    mapped.insert("type".into(), json!("url_citation"));
    for (key, source) in [
        ("url", "url"),
        ("title", "title"),
        ("start_index", "startIndex"),
        ("end_index", "endIndex"),
    ] {
        put(&mut mapped, key, annotation.get(source));
    }
    Some(Value::Object(mapped))
}

fn image(fields: &Map<String, Value>) -> Value {
    let source = fields.get("source").unwrap_or(&Value::Null);
    let mut part = Map::new();
    part.insert("type".into(), json!("input_image"));
    match string(source, "kind") {
        Some("file") => put(&mut part, "file_id", source.get("fileId")),
        Some("url") => put(&mut part, "image_url", source.get("url")),
        _ => {
            part.insert("image_url".into(), json!(data_url(source)));
        }
    }
    put(&mut part, "detail", fields.get("detail"));
    Value::Object(part)
}

fn document(fields: &Map<String, Value>) -> Value {
    let source = fields.get("source").unwrap_or(&Value::Null);
    match string(source, "kind") {
        Some(kind @ ("file" | "url")) => {
            let (key, from) = if kind == "file" {
                ("file_id", "fileId")
            } else {
                ("file_url", "url")
            };
            let mut part = Map::new();
            part.insert("type".into(), json!("input_file"));
            put(&mut part, key, source.get(from));
            Value::Object(part)
        }
        _ => json!({
            "type": "input_file",
            "filename": fields.get("filename").filter(|value| !value.is_null()).cloned()
                .unwrap_or_else(|| json!("document.pdf")),
            "file_data": data_url(source),
        }),
    }
}

fn data_url(source: &Value) -> String {
    let media_type = source.get("mediaType").map_or_else(|| "undefined".into(), js_string);
    let data = source.get("data");
    let encoded = data
        .and_then(|value| string(value, "$bytes"))
        .map_or_else(|| data.map_or_else(|| "undefined".into(), js_string), str::to_owned);
    format!("data:{media_type};base64,{encoded}")
}

fn control_item(block: &ContentBlock) -> Option<Value> {
    let fields = &block.fields;
    match block.kind.as_str() {
        "reasoning" => reasoning(fields),
        "native-tool-call" => native_replay(fields),
        "tool-call" => {
            let mut item = Map::new();
            item.insert("type".into(), json!("function_call"));
            put(&mut item, "call_id", fields.get("id"));
            put(&mut item, "name", fields.get("name"));
            let args = fields
                .get("arguments")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty());
            item.insert("arguments".into(), json!(args.unwrap_or("{}")));
            Some(Value::Object(item))
        }
        "tool-result" => {
            let mut item = Map::new();
            item.insert("type".into(), json!("function_call_output"));
            put(&mut item, "call_id", fields.get("toolCallId"));
            item.insert("output".into(), tool_result(list(fields.get("content"))));
            Some(Value::Object(item))
        }
        _ => None,
    }
}

fn tool_result(blocks: &[Value]) -> Value {
    if blocks
        .iter()
        .any(|block| matches!(string(block, "type"), Some("image" | "document")))
    {
        return Value::Array(
            blocks
                .iter()
                .filter_map(|block| content_part(string(block, "type")?, block.as_object()?, false))
                .collect(),
        );
    }
    let text = blocks
        .iter()
        .filter(|block| string(block, "type") == Some("text"))
        .map(|block| {
            block
                .get("text")
                .filter(|value| !value.is_null())
                .map_or_else(String::new, js_string)
        })
        .collect::<Vec<_>>()
        .join("\n");
    json!(text)
}

fn native_replay(fields: &Map<String, Value>) -> Option<Value> {
    let item = fields.get("providerState")?;
    let kind @ ("web_search_call" | "image_generation_call") = string(item, "type")? else {
        return None;
    };
    let mut replay = Map::new();
    replay.insert("type".into(), json!(kind));
    for key in ["id", "status"] {
        put(&mut replay, key, item.get(key).filter(|value| value.is_string()));
    }
    if kind == "web_search_call" {
        put(&mut replay, "action", item.get("action"));
    } else {
        let generated = list(fields.get("content"))
            .iter()
            .filter(|block| string(block, "type") == Some("image"))
            .filter_map(|block| block.get("source"))
            .find(|source| string(source, "kind") == Some("base64"))
            .and_then(|source| source.get("data"));
        let result = generated
            .filter(|value| !value.is_null())
            .or_else(|| item.get("result"))
            .filter(|value| value.is_string() || value.is_null());
        put(&mut replay, "result", result);
    }
    Some(Value::Object(replay))
}

fn reasoning(fields: &Map<String, Value>) -> Option<Value> {
    let state = fields.get("providerState").unwrap_or(&Value::Null);
    let id = string(state, "id");
    let encrypted = string(state, "encryptedContent");
    if id.is_none() && encrypted.is_none() {
        return None;
    }
    let stored_summary = state.get("summary").and_then(Value::as_array);
    let raw: Vec<_> = list(state.get("content"))
        .iter()
        .filter(|value| nonempty(value.as_str()))
        .cloned()
        .collect();
    let text = fields.get("text").filter(|value| nonempty(value.as_str()));
    let content_kind = fields.get("kind").and_then(Value::as_str) == Some("content");
    let flags = u32::from(id.is_some())
        | (u32::from(encrypted.is_some()) << 1)
        | (u32::from(stored_summary.is_some()) << 2)
        | (u32::from(!raw.is_empty()) << 3);
    let has_raw = !raw.is_empty();
    let content = match replay_content(flags) {
        1 => Some(raw),
        2 if content_kind => text.map(|text| vec![text.clone()]),
        _ => None,
    };
    let summary_flags = u32::from(stored_summary.is_some_and(|summary| !summary.is_empty()))
        | (u32::from(content.is_some()) << 1)
        | (u32::from(has_raw) << 2);
    let summary = match replay_summary(summary_flags) {
        1 => stored_summary.cloned().unwrap_or_default(),
        2 if !content_kind => text.cloned().into_iter().collect(),
        _ => Vec::new(),
    };
    let mut item = Map::new();
    item.insert("type".into(), json!("reasoning"));
    put(&mut item, "id", id.map(|id| json!(id)).as_ref());
    item.insert("summary".into(), paragraphs(summary, "summary_text"));
    if let Some(content) = content {
        item.insert("content".into(), paragraphs(content, "reasoning_text"));
    }
    put(
        &mut item,
        "encrypted_content",
        encrypted.map(|text| json!(text)).as_ref(),
    );
    Some(Value::Object(item))
}

fn nonempty(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty())
}

fn paragraphs(parts: Vec<Value>, kind: &str) -> Value {
    Value::Array(
        parts
            .into_iter()
            .map(|text| json!({ "type": kind, "text": text }))
            .collect(),
    )
}
