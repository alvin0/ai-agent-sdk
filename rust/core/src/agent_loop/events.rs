use serde_json::{Value, json};

pub fn tool_start(input: &Value) -> Value {
    let tool = input.get("toolName").and_then(Value::as_str).unwrap_or_default();
    let attributes = json!({
        "gen_ai.operation.name": "execute_tool",
        "gen_ai.tool.name": tool,
        "gen_ai.tool.call.id": input.get("callId"),
    });
    let mut attributes = attributes.as_object().cloned().unwrap_or_default();
    if input.get("recovered") == Some(&Value::Bool(true)) {
        attributes.insert("sdk.tool.recovered".into(), Value::Bool(true));
    }
    if let Some(parent) = input.get("parentCallId") {
        attributes.insert("sdk.tool.parent_call_id".into(), parent.clone());
    }
    json!({ "type": "span-start", "name": format!("execute_tool {tool}"), "kind": "execute_tool",
        "attributes": attributes, "input": input.get("rawArguments") })
}

pub fn tool_result(input: &Value) -> Value {
    let mut event = serde_json::Map::new();
    event.insert("type".into(), json!("tool-result"));
    for (name, flag) in [("declined", true), ("recovered", true), ("dispatched", false)] {
        if input.get(name) == Some(&Value::Bool(flag)) {
            event.insert(name.into(), json!(flag));
        }
    }
    Value::Object(event)
}

pub fn tool_end(input: &Value) -> Value {
    let error = input.get("error");
    let status = input
        .get("status")
        .cloned()
        .unwrap_or_else(|| json!(if error.is_some() { "error" } else { "success" }));
    let mut event = serde_json::Map::new();
    event.insert("type".into(), json!("span-end"));
    event.insert("status".into(), status);
    if let Some(error) = error {
        event.insert(
            "error".into(),
            json!({
                "type": "ToolError", "message": error.get("message"), "code": error.get("code"),
            }),
        );
    }
    Value::Object(event)
}
