use super::{Fault, js_trim, string};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    if operation == "credential" {
        return credential(input);
    }
    if operation == "authPlan" {
        return Ok(plan(
            string(input.get(0)),
            string(input.get(1)),
            input.get(2).and_then(Value::as_str),
        ));
    }
    let scheme = input.get(0).unwrap_or(&Value::Null);
    let kind = string(scheme.get("kind"));
    let name = string(scheme.get("name"));
    let shape = plan(kind, name, scheme.get("label").and_then(Value::as_str));
    let field = string(shape.get("field"));
    if field.is_empty() {
        return Ok(json!({ "headers": {}, "query": {} }));
    }
    let value = credential(&json!([scheme.get(field), input.get(1), shape.get("label")]))?;
    Ok(auth_value(kind, name, value))
}

pub(super) fn auth_value(kind: &str, name: &str, value: Value) -> Value {
    match kind {
        "bearer" => json!({ "headers": { "authorization": format!("Bearer {}", string(Some(&value))) }, "query": {} }),
        "header" => json!({ "headers": { (name): value }, "query": {} }),
        "query" => json!({ "headers": {}, "query": { (name): value } }),
        "dynamic" => json!({ "headers": value, "query": {} }),
        _ => json!({ "headers": {}, "query": {} }),
    }
}

fn plan(kind: &str, name: &str, label: Option<&str>) -> Value {
    let (field, fallback) = match kind {
        "bearer" => ("token", "the \u{60}auth.token\u{60} option".into()),
        "header" => ("value", format!("the \u{60}{name}\u{60} credential")),
        "query" => ("value", format!("the \u{60}{name}\u{60} query credential")),
        _ => return Value::Null,
    };
    json!({ "field": field, "label": label.unwrap_or(&fallback) })
}

fn credential(input: &Value) -> Result<Value, Fault> {
    let display = string(input.get(1));
    let label = string(input.get(2));
    let value = input
        .get(0)
        .and_then(Value::as_str)
        .ok_or_else(|| Fault::type_error("raw.trim is not a function"))?;
    let value = js_trim(value);
    if value.is_empty() {
        return Err(Fault::sdk(
            "INVALID_CREDENTIAL",
            format!("{display}: the API key resolved from {label} is blank; set {label} to the raw key"),
        ));
    }
    if !value.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
        return Err(Fault::sdk(
            "INVALID_CREDENTIAL",
            format!(
                concat!(
                    "{}: the API key resolved from {} contains characters no HTTP header can carry; ",
                    "set {} to the raw key alone"
                ),
                display, label, label,
            ),
        ));
    }
    Ok(json!(value))
}

pub(in crate::provider_http) fn hex_digest(bytes: Option<&Value>) -> Value {
    use std::fmt::Write;
    let mut output = String::new();
    for byte in bytes
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
    {
        let _ = write!(output, "{byte:02x}");
    }
    json!(output)
}
