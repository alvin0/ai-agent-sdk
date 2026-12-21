use super::{GenerateOptions, Json, Object, Value, WireError, enabled, invalid};
use crate::model::{ToolChoice, ToolDefinition};

pub(super) fn tool_fields<'a>(
    body: &mut Object<'a>,
    options: &'a GenerateOptions,
    dialect: &Value,
    schemas: &'a [Option<Box<serde_json::value::RawValue>>],
) -> Result<(), WireError> {
    let Some(tools) = options
        .tools
        .as_ref()
        .filter(|tools| !tools.is_empty() && enabled(dialect, "tools"))
    else {
        return Ok(());
    };
    body.insert(
        "tools",
        Json::Array(
            tools
                .iter()
                .enumerate()
                .map(|(index, tool)| function_tool(tool, schemas.get(index).and_then(Option::as_deref)))
                .collect::<Result<Vec<_>, _>>()?,
        ),
    );
    if let Some(choice) = &options.tool_choice {
        let choice = match choice {
            ToolChoice::Mode(mode) => Json::text(mode.as_str()),
            ToolChoice::Named(tool) if native_tool(tool) => {
                return Err(invalid(format!(
                    "Chat Completions cannot be forced to call the provider-native tool \"{}\"",
                    tool.name
                )));
            }
            ToolChoice::Named(tool) => Json::tagged("function", Object::with("name", Json::text(tool.name.as_str()))),
        };
        body.insert("tool_choice", choice);
    }
    if enabled(dialect, "parallelToolCalls") {
        body.insert("parallel_tool_calls", Json::Boolean(true));
    }
    Ok(())
}

fn native_tool(tool: &ToolDefinition) -> bool {
    tool.fields.get("type").and_then(Value::as_str) == Some("native")
}

fn function_tool<'a>(
    tool: &'a ToolDefinition,
    schema: Option<&'a serde_json::value::RawValue>,
) -> Result<Json<'a>, WireError> {
    if native_tool(tool) {
        return Err(invalid(format!(
            "Chat Completions does not support the provider-native tool \"{}\"",
            tool.name
        )));
    }
    let mut function = Object::with("name", Json::text(tool.name.as_str()));
    function.put("description", tool.fields.get("description"));
    let parameters = tool.fields.get("parameters").filter(|value| value.is_object());
    function.insert(
        "parameters",
        match schema {
            Some(raw) if raw.get().starts_with('{') => Json::Canonical(raw),
            _ => parameters.map_or_else(|| Json::Object(Object::new()), Json::Borrowed),
        },
    );
    Ok(Json::tagged("function", function))
}
