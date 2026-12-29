//! Replay the recorded caller objects as data fields and keep retained values in the fixture.
use super::{Value, dispatch, json, value_kind};
use serde_json::Map;

fn plan(operation: &str, input: &Value, context: bool) -> Result<Value, Value> {
    let mut fields = Map::new();
    for (key, value) in input.as_object().into_iter().flatten() {
        fields.insert(key.clone(), json!({"kind":value_kind(value),"value":value}));
    }
    let packet = json!({"fields":fields,"context":context});
    dispatch(operation, &packet, &mut |name, _| Err(json!({"unexpected":name})))
}

/// Apply the ordered projection to the example's scalar options.
pub(super) fn capture(operation: &str, input: &Value) -> Result<Value, Value> {
    let reply = plan(operation, input, false)?;
    if let Some(error) = reply.get("error") {
        return Err(error.clone());
    }
    let mut output = Map::new();
    for action in reply.get("actions").and_then(Value::as_array).into_iter().flatten() {
        let name = action.get(0).and_then(Value::as_str).ok_or(Value::Null)?;
        let value = input.get(name).ok_or(Value::Null)?;
        output.insert(name.to_owned(), value.clone());
    }
    Ok(Value::Object(output))
}

/// Reconstitute the same slots as the runtime agent binding for these model fixtures.
pub(super) fn bind(input: &Value) -> Result<Value, Value> {
    let reply = plan("agentBind", input, true)?;
    if let Some(message) = reply.get("effortError").filter(|value| !value.is_null()) {
        return Err(json!({"name":"TypeError","message":message}));
    }
    let mut legacy = Map::new();
    for field in reply.get("legacy").and_then(Value::as_array).into_iter().flatten() {
        let key = field.as_str().ok_or(Value::Null)?;
        legacy.insert(key.to_owned(), input.get(key).cloned().ok_or(Value::Null)?);
    }
    let sources = if reply.get("sources") == Some(&Value::Bool(false)) {
        json!([])
    } else {
        input.get("toolSources").cloned().ok_or(Value::Null)?
    };
    let mut output = Map::new();
    output.insert("model".into(), input.get("model").cloned().ok_or(Value::Null)?);
    output.insert("legacy".into(), Value::Object(legacy));
    output.insert("toolSources".into(), sources);
    if let Some(tokens) = input.get("maxTokens") {
        output.insert("maxTokens".into(), tokens.clone());
    }
    Ok(Value::Object(output))
}
