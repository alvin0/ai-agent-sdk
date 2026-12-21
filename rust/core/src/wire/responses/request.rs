use super::{js_string, list, output_format, put, truthy};
use crate::model::{GenerateOptions, ModelErrorCode, ProtocolRequest, ToolChoice, ToolDefinition, WireError};
use serde_json::{Map, Value, json};

mod content;

pub fn serialize(request: &ProtocolRequest, dialect: &Value) -> Result<Value, WireError> {
    let options = &request.options;
    let mut body = Map::new();
    body.insert("model".into(), json!(options.model));
    let (instructions, input) = content::inputs(options, dialect.get("messagePhase") == Some(&Value::Bool(true)));
    if !instructions.is_empty() {
        body.insert("instructions".into(), json!(instructions));
    }
    body.insert("input".into(), Value::Array(input));
    tool_options(&mut body, options)?;
    reasoning_options(&mut body, options, dialect);
    dialect_options(&mut body, request, dialect)?;
    if dialect.get("sampling").is_some_and(truthy) {
        put(&mut body, "temperature", options.extra.get("temperature"));
        put(&mut body, "top_p", options.extra.get("topP"));
    }
    body.insert("stream".into(), Value::Bool(true));
    Ok(Value::Object(body))
}

fn tool_options(body: &mut Map<String, Value>, options: &GenerateOptions) -> Result<(), WireError> {
    if let Some(tools) = options.tools.as_ref().filter(|tools| !tools.is_empty()) {
        let tools = tools.iter().map(tool_of).collect::<Result<Vec<_>, _>>()?;
        body.insert("tools".into(), Value::Array(tools));
        body.insert("parallel_tool_calls".into(), Value::Bool(true));
    }
    if let Some(choice) = &options.tool_choice {
        let choice = match choice {
            ToolChoice::Mode(mode) => json!(mode),
            ToolChoice::Named(tool) if tool.fields.get("type").and_then(Value::as_str) == Some("native") => {
                json!({ "type": tool.name.replace('-', "_") })
            }
            ToolChoice::Named(tool) => json!({ "type": "function", "name": tool.name }),
        };
        body.insert("tool_choice".into(), choice);
    }
    Ok(())
}

fn tool_of(tool: &ToolDefinition) -> Result<Value, WireError> {
    let fields = &tool.fields;
    if fields.get("type").and_then(Value::as_str) != Some("native") {
        let mut wire = Map::new();
        wire.insert("type".into(), json!("function"));
        wire.insert("name".into(), json!(tool.name));
        put(&mut wire, "description", fields.get("description"));
        wire.insert("strict".into(), Value::Bool(false));
        put(&mut wire, "parameters", fields.get("parameters"));
        return Ok(Value::Object(wire));
    }
    if tool.name == "web-search" {
        return web_search(fields);
    }
    let mut wire = Map::new();
    wire.insert("type".into(), json!("image_generation"));
    for (key, source) in [
        ("size", "size"),
        ("quality", "quality"),
        ("output_format", "format"),
        ("background", "background"),
        ("partial_images", "partialImages"),
    ] {
        put(&mut wire, key, fields.get(source));
    }
    Ok(Value::Object(wire))
}

fn web_search(fields: &Map<String, Value>) -> Result<Value, WireError> {
    for (field, message) in [
        (
            "blockedDomains",
            "OpenAI Responses web search does not support blockedDomains; use allowedDomains",
        ),
        ("maxUses", "OpenAI Responses web search does not support maxUses"),
    ] {
        if fields.contains_key(field) {
            return Err(WireError::new(ModelErrorCode::InvalidRequest, message));
        }
    }
    let mut wire = Map::new();
    wire.insert("type".into(), json!("web_search"));
    put(&mut wire, "search_context_size", fields.get("searchContextSize"));
    if let Some(domains) = fields.get("allowedDomains") {
        wire.insert("filters".into(), json!({ "allowed_domains": domains }));
    }
    if let Some(location) = fields.get("userLocation") {
        let mut mapped = Map::new();
        mapped.insert("type".into(), json!("approximate"));
        if let Some(location) = location.as_object() {
            mapped.extend(location.clone());
        }
        wire.insert("user_location".into(), Value::Object(mapped));
    }
    put(&mut wire, "search_content_types", fields.get("searchContentTypes"));
    Ok(Value::Object(wire))
}

fn reasoning_options(body: &mut Map<String, Value>, options: &GenerateOptions, dialect: &Value) {
    let mut reasoning = Map::new();
    if let Some(effort) = &options.reasoning_effort {
        reasoning.insert("effort".into(), json!(js_string(&effort.0)));
    }
    put(&mut reasoning, "summary", dialect.get("reasoningSummary"));
    if !reasoning.is_empty() {
        body.insert("reasoning".into(), Value::Object(reasoning));
    }
}

fn dialect_options(body: &mut Map<String, Value>, request: &ProtocolRequest, dialect: &Value) -> Result<(), WireError> {
    if let Some(format) = &request.options.output_format {
        match output_format(
            format.kind == "text",
            dialect.get("structuredOutputs").is_some_and(truthy),
        ) {
            0 => {}
            1 => {
                body.insert("text".into(), json!({ "format": { "type": "text" } }));
            }
            2 => {
                let mut schema = Map::new();
                schema.insert("type".into(), json!("json_schema"));
                put(&mut schema, "name", format.fields.get("name"));
                put(&mut schema, "schema", format.fields.get("schema"));
                schema.insert("strict".into(), Value::Bool(true));
                body.insert("text".into(), json!({ "format": schema }));
            }
            _ => {
                return Err(WireError::new(
                    ModelErrorCode::InvalidRequest,
                    "This Responses endpoint does not support JSON Schema output",
                ));
            }
        }
    }
    put(body, "store", dialect.get("store"));
    if !list(dialect.get("include")).is_empty() {
        put(body, "include", dialect.get("include"));
    }
    put(body, "prompt_cache_key", dialect.get("promptCacheKey"));
    if dialect.get("maxOutputTokens").is_some_and(truthy) {
        put(body, "max_output_tokens", request.max_tokens.as_ref());
    }
    Ok(())
}
