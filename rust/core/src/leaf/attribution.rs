use serde_json::{Value, json};

pub(super) fn format(action: &str, input: &Value) -> Value {
    let text = |key| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let value = format!("{}/{} (+{})", text("product"), text("version"), text("url"));
    if action == "attributionHeaders" {
        json!({ "user-agent": value })
    } else {
        Value::String(value)
    }
}
