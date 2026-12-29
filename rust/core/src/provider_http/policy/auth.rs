use super::{Fault, js_trim, string};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    if operation == "credential" {
        return credential(input);
    }
    if operation == "credentialFacts" {
        let bounds = input.get(0).and_then(Value::as_array);
        let low = bounds.and_then(|pair| pair.first()).and_then(Value::as_u64);
        let high = bounds.and_then(|pair| pair.last()).and_then(Value::as_u64);
        validate(input, low.zip(high))?;
        return Ok(Value::Null);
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
    let target = string(shape.get("target"));
    let key = string(shape.get("name"));
    let prefix = string(shape.get("prefix"));
    let mut output = json!({ "headers": {}, "query": {} });
    if let Some(fields) = output.get_mut(target) {
        *fields = json!({ (key): format!("{prefix}{}", string(Some(&value))) });
    }
    Ok(output)
}

fn plan(kind: &str, name: &str, label: Option<&str>) -> Value {
    let (field, fallback) = match kind {
        "bearer" => ("token", "the \u{60}auth.token\u{60} option".into()),
        "header" => ("value", format!("the \u{60}{name}\u{60} credential")),
        "query" => ("value", format!("the \u{60}{name}\u{60} query credential")),
        _ => return Value::Null,
    };
    let target = if kind == "query" { "query" } else { "headers" };
    let (name, prefix) = if kind == "bearer" {
        ("authorization", "Bearer ")
    } else {
        (name, "")
    };
    json!({
        "field": field, "label": label.unwrap_or(&fallback), "target": target, "name": name, "prefix": prefix
    })
}

fn credential(input: &Value) -> Result<Value, Fault> {
    let value = input
        .get(0)
        .and_then(Value::as_str)
        .ok_or_else(|| Fault::type_error("raw.trim is not a function"))?;
    let value = js_trim(value);
    let codes = value.encode_utf16().map(u64::from);
    validate(input, codes.clone().min().zip(codes.max()))?;
    Ok(json!(value))
}

fn valid_codes(low: u64, high: u64) -> bool {
    low >= 0x21 && high <= 0x7e
}

/// Validate host-supplied character bounds without the credential itself.
pub fn credential_allowed(bounds: Option<(u8, u8)>) -> bool {
    bounds.is_some_and(|(low, high)| valid_codes(u64::from(low), u64::from(high)))
}

fn validate(input: &Value, bounds: Option<(u64, u64)>) -> Result<(), Fault> {
    let display = string(input.get(1));
    let label = string(input.get(2));
    let Some((low, high)) = bounds else {
        return Err(Fault::sdk(
            "INVALID_CREDENTIAL",
            format!("{display}: the API key resolved from {label} is blank; set {label} to the raw key"),
        ));
    };
    if !valid_codes(low, high) {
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
    Ok(())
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
