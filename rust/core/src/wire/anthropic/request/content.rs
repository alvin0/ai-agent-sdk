use crate::model::WireError;
use crate::wire::codec::{copy_fields, invalid, js_trim, list, put, string, tag};
use serde_json::{Map, Value, json};

pub(super) fn append(
    output: &mut Vec<Value>,
    kind: &str,
    fields: &Map<String, Value>,
    replay: &mut super::Replay,
) -> Result<(), WireError> {
    let block = match kind {
        "text" => text(fields),
        "image" => Some(image(fields.get("source").unwrap_or(&Value::Null))?),
        "document" => Some(document(fields)),
        "reasoning" => fields.get("providerState").and_then(|state| reasoning(fields, state)),
        "tool-call" => Some(tool_call(fields, replay)),
        "tool-result" => Some(tool_result(fields)?),
        "native-tool-call" => {
            if let Some(state) = fields.get("providerState") {
                output.extend(
                    ["call", "result"]
                        .into_iter()
                        .filter_map(|key| state.get(key).and_then(native)),
                );
            }
            None
        }
        _ => None,
    };
    output.extend(block);
    Ok(())
}

fn text(fields: &Map<String, Value>) -> Option<Value> {
    let text = fields.get("text")?.as_str()?;
    if js_trim(text).is_empty() {
        return None;
    }
    let citations = list(fields.get("annotations"))
        .iter()
        .filter(|annotation| string(annotation, "type") == Some("url-citation"))
        .filter_map(|annotation| annotation.get("providerState"))
        .filter(|citation| string(citation, "type").is_some())
        .collect::<Vec<_>>();
    let mut block = tag("text");
    block.insert("text".into(), json!(text));
    if !citations.is_empty() {
        block.insert("citations".into(), json!(citations));
    }
    Some(Value::Object(block))
}

fn source(source: &Value, document: bool) -> Result<Value, WireError> {
    let (kind, fields): (&str, &[(&str, &str)]) = match string(source, "kind") {
        Some("url") => ("url", &[("url", "url")]),
        Some("file") if document => ("file", &[("fileId", "file_id")]),
        Some("base64") => ("base64", &[("mediaType", "media_type"), ("data", "data")]),
        _ if document => ("base64", &[("mediaType", "media_type"), ("data", "data")]),
        _ => {
            return Err(invalid(
                "Anthropic image inputs support URL or base64 sources, not file ids",
            ));
        }
    };
    let mut wire = tag(kind);
    if let Some(source) = source.as_object() {
        copy_fields(&mut wire, source, fields);
    }
    Ok(Value::Object(wire))
}

fn image(value: &Value) -> Result<Value, WireError> {
    Ok(json!({ "type": "image", "source": source(value, false)? }))
}

fn document(fields: &Map<String, Value>) -> Value {
    let mut block = tag("document");
    if let Ok(source) = source(fields.get("source").unwrap_or(&Value::Null), true) {
        block.insert("source".into(), source);
    }
    put(
        &mut block,
        "title",
        fields
            .get("title")
            .filter(|value| !value.is_null())
            .or_else(|| fields.get("filename")),
    );
    put(&mut block, "context", fields.get("context"));
    if let Some(citations) = fields.get("citations") {
        block.insert("citations".into(), json!({ "enabled": citations }));
    }
    Value::Object(block)
}

fn reasoning(fields: &Map<String, Value>, state: &Value) -> Option<Value> {
    match string(state, "kind")? {
        "redacted_thinking" => Some(json!({ "type": "redacted_thinking", "data": string(state, "data")? })),
        "thinking" => {
            let mut wire = tag("thinking");
            put(&mut wire, "thinking", fields.get("text"));
            wire.insert("signature".into(), json!(string(state, "signature")?));
            Some(Value::Object(wire))
        }
        _ => None,
    }
}

fn tool_call(fields: &Map<String, Value>, replay: &mut super::Replay) -> Value {
    let mut block = tag("tool_use");
    copy_fields(&mut block, fields, &[("id", "id"), ("name", "name")]);
    let arguments = fields
        .get("arguments")
        .and_then(Value::as_str)
        .map(|arguments| replay.argument(arguments))
        .unwrap_or_else(|| json!({}));
    block.insert("input".into(), arguments);
    Value::Object(block)
}

fn tool_result(fields: &Map<String, Value>) -> Result<Value, WireError> {
    let mut parts = Vec::new();
    let mut text_only = true;
    for block in list(fields.get("content")) {
        match string(block, "type") {
            Some("text") => {
                let mut text = tag("text");
                put(&mut text, "text", block.get("text"));
                parts.push(Value::Object(text));
            }
            Some("image") => {
                text_only = false;
                parts.push(image(block.get("source").unwrap_or(&Value::Null))?);
            }
            _ => {}
        }
    }
    let content = if text_only {
        json!(
            parts
                .iter()
                .map(|part| string(part, "text").unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n")
        )
    } else {
        Value::Array(parts)
    };
    let mut wire = tag("tool_result");
    put(&mut wire, "tool_use_id", fields.get("toolCallId"));
    wire.insert("content".into(), content);
    if fields.get("isError") == Some(&Value::Bool(true)) {
        wire.insert("is_error".into(), json!(true));
    }
    Ok(Value::Object(wire))
}

fn native(candidate: &Value) -> Option<Value> {
    match string(candidate, "type")? {
        "server_tool_use" => Some(json!({
            "type": "server_tool_use", "id": string(candidate, "id")?, "name": string(candidate, "name")?,
            "input": candidate.get("input").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!({})),
        })),
        "web_search_tool_result" => {
            let mut result = tag("web_search_tool_result");
            result.insert("tool_use_id".into(), json!(string(candidate, "tool_use_id")?));
            put(&mut result, "content", candidate.get("content"));
            put(&mut result, "caller", candidate.get("caller"));
            Some(Value::Object(result))
        }
        _ => None,
    }
}
