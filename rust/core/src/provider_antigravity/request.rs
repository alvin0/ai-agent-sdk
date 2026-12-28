use super::{array, include, raw_text, text};
use crate::provider_http::policy::Fault;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

type Object = Map<String, Value>;

fn invalid(message: impl std::fmt::Display) -> Fault {
    Fault::model("INVALID_REQUEST", format!("Antigravity: {message}"))
}

fn inline(block: &Value, message: &str) -> Result<Value, Fault> {
    let source = block.get("source").unwrap_or(&Value::Null);
    if text(source, "kind") != "base64" {
        return Err(invalid(message));
    }
    Ok(json!({ "inlineData": { "mimeType": source.get("mediaType"), "data": source.get("data") } }))
}

fn tool_result(block: &Value, names: &HashMap<String, Value>) -> Result<Value, Fault> {
    let id = text(block, "toolCallId");
    let name = names
        .get(id)
        .ok_or_else(|| invalid("tool result has no matching function call"))?;
    let mut parts = Vec::new();
    let mut output = Vec::new();
    for part in array(block, "content") {
        match text(part, "type") {
            "text" => output.push(text(part, "text")),
            "image" => parts.push(inline(part, "tool media requires inline images")?),
            _ => return Err(invalid("tool media requires inline images")),
        }
    }
    let field = if block.get("isError") == Some(&Value::Bool(true)) {
        "error"
    } else {
        "output"
    };
    let mut result = Object::from_iter([
        ("id".into(), json!(id)),
        ("name".into(), name.clone()),
        ("response".into(), json!({ field: output.join("\n") })),
    ]);
    if !parts.is_empty() {
        result.insert("parts".into(), json!(parts));
    }
    Ok(json!({ "functionResponse": result }))
}

fn part(block: &Value, names: &HashMap<String, Value>, signed: bool) -> Result<Option<Value>, Fault> {
    let body = match text(block, "type") {
        "text" if !signed && text(block, "text").is_empty() => return Ok(None),
        "text" => json!({ "text": block.get("text") }),
        "reasoning" => {
            let signature = block
                .get("providerState")
                .and_then(|state| raw_text(state, "thoughtSignature"));
            let Some(signature) = signature else { return Ok(None) };
            json!({ "thought": true, "text": block.get("text"), "thoughtSignature": signature })
        }
        "image" | "document" => inline(block, "images and documents require inline base64 data")?,
        "tool-call" => {
            let args = crate::js_json_utf16::decode(text(block, "arguments").into());
            let args: Value = crate::js_json_utf16::from_host(&args)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| invalid("function-call arguments must be a JSON object"))?;
            json!({ "functionCall": { "id": block.get("id"), "name": block.get("name"), "args": args } })
        }
        "tool-result" => tool_result(block, names)?,
        kind => return Err(invalid(format!("unsupported content block {kind}"))),
    };
    Ok(Some(body))
}

fn signature<'a>(message: &'a Value, block: &Value, index: usize) -> Option<&'a str> {
    let source = message.get("source")?;
    if text(source, "kind") != "model" {
        return None;
    }
    let state = source.get("replayState")?;
    if text(state.get("response")?, "protocol") != "antigravity" {
        return None;
    }
    let metadata = array(state, "blocks").get(index)?;
    if text(metadata, "blockType") == "image" && text(block, "type") != "image" {
        return None;
    }
    raw_text(metadata, "thoughtSignature")
}

fn contents(messages: &[Value]) -> Result<Vec<Value>, Fault> {
    let mut names = HashMap::new();
    let mut contents: Vec<(&str, Vec<Value>)> = Vec::new();
    for message in messages {
        let blocks = array(message, "content");
        for block in blocks.iter().filter(|block| text(block, "type") == "tool-call") {
            names.insert(text(block, "id").into(), block.get("name").cloned().unwrap_or_default());
        }
        let role = match text(message, "role") {
            "system" => continue,
            "assistant" => "model",
            _ => "user",
        };
        let mut parts = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            let signature = signature(message, block, index);
            if let Some(mut body) = part(block, &names, signature.is_some())? {
                include(
                    &mut body,
                    "thoughtSignature",
                    signature.map(|value| json!(value)).as_ref(),
                );
                parts.push(body);
            }
        }
        if parts.is_empty() {
            continue;
        }
        if let Some((_, previous_parts)) = contents.last_mut().filter(|entry| entry.0 == role) {
            previous_parts.append(&mut parts);
        } else {
            contents.push((role, parts));
        }
    }
    Ok(contents
        .into_iter()
        .map(|(role, parts)| json!({ "role": role, "parts": parts }))
        .collect())
}

fn config(input: &Value, options: &Value) -> Result<Value, Fault> {
    let mut config = json!({});
    let model = input.get("model").unwrap_or(&Value::Null);
    if super::image_model(text(options, "model")) || array(model, "outputModalities").iter().any(|m| m == "image") {
        include(&mut config, "responseModalities", Some(&json!(["TEXT", "IMAGE"])));
    }
    include(&mut config, "maxOutputTokens", input.get("maxTokens"));
    for (field, key) in [
        ("temperature", "temperature"),
        ("topP", "topP"),
        ("stopSequences", "stop"),
    ] {
        include(&mut config, field, options.get(key));
    }
    if let Some(effort) = options.get("reasoningEffort") {
        let upper = effort.as_str().map_or_else(|| effort.to_string(), str::to_uppercase);
        include(
            &mut config,
            "thinkingConfig",
            Some(&json!({ "thinkingLevel": upper, "includeThoughts": true })),
        );
    }
    if let Some(output) = options.get("outputFormat").filter(|v| text(v, "type") == "json_schema") {
        let schema = super::schema::expand_root(output.get("schema").unwrap_or(&Value::Null))?;
        include(&mut config, "responseMimeType", Some(&json!("application/json")));
        include(&mut config, "responseSchema", Some(&schema));
    }
    Ok(config)
}

fn tool_config(choice: &Value) -> Result<Value, Fault> {
    if choice.is_object() && text(choice, "type") == "native" {
        return Err(invalid("native tool choice is unsupported"));
    }
    let mode = match choice.as_str() {
        Some("none") => "NONE",
        Some("required") => "ANY",
        _ if choice.is_object() => "ANY",
        _ => "AUTO",
    };
    let mut config = json!({ "mode": mode });
    if choice.is_object() {
        include(&mut config, "allowedFunctionNames", Some(&json!([choice.get("name")])));
    }
    Ok(json!({ "functionCallingConfig": config }))
}

pub(super) fn serialize(input: &Value) -> Result<Value, Fault> {
    let options = input.get("options").unwrap_or(&Value::Null);
    let messages = array(options, "messages");
    let system = std::iter::once(text(options, "system"))
        .chain(
            messages
                .iter()
                .filter(|message| text(message, "role") == "system")
                .flat_map(|message| array(message, "content"))
                .filter(|block| text(block, "type") == "text")
                .map(|block| text(block, "text")),
        )
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut declarations = Vec::new();
    for tool in array(options, "tools") {
        if text(tool, "type") == "native" {
            return Err(invalid("provider-native tools are not supported on this route"));
        }
        let mut declaration = json!({});
        include(&mut declaration, "name", tool.get("name"));
        include(&mut declaration, "description", tool.get("description"));
        include(&mut declaration, "parametersJsonSchema", tool.get("parameters"));
        declarations.push(declaration);
    }
    let tool = options.get("toolChoice").map(tool_config).transpose()?;
    let mut result = json!({ "contents": contents(messages)?, "generationConfig": config(input, options)? });
    if !system.is_empty() {
        include(
            &mut result,
            "systemInstruction",
            Some(&json!({ "role": "user", "parts": [{ "text": system }] })),
        );
    }
    if !declarations.is_empty() {
        include(
            &mut result,
            "tools",
            Some(&json!([{ "functionDeclarations": declarations }])),
        );
    }
    include(&mut result, "toolConfig", tool.as_ref());
    Ok(result)
}
