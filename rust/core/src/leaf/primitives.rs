use serde_json::Value;

pub(super) fn unreachable_variant(input: &Value) -> Value {
    let value = input.get("value").and_then(Value::as_str).unwrap_or_default();
    let message = match input.get("context").and_then(Value::as_str) {
        Some(context) => format!("unreachable variant in {context}: {value}"),
        None => format!("unreachable variant: {value}"),
    };
    Value::String(message)
}
