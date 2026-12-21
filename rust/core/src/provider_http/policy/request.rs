use super::{Fault, Host, string};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "modalities" => check_modalities(input, host),
        "requestTokens" => request_tokens(host),
        "requestBody" => request_body(host),
        "requestPath" => request_path(host),
        "adapterRequest" => generation_request(input, host),
        "adapterConnect" => adapter_connect(input, host),
        "dialect" => dialect(host),
        _ => Err(Fault::type_error("Unknown HTTP request policy operation")),
    }
}

fn generation_request(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    host.call("accounting", Value::Null)?;
    check_modalities(input, host)?;
    let tokens = request_tokens(host)?;
    let fields = request_fields(tokens, host)?;
    host.call("makeRequest", fields)?;
    let limits = host.call("limits", Value::Null)?;
    let codec = host.call("codec", Value::Null)?;
    let error_code = host.call("errorCode", Value::Null)?;
    if codec.is_null() {
        host.call("translator", Value::Null)?;
    }
    let log_response = host.call("responseLogger", Value::Null)?;
    let log_request = host.call("requestLogger", Value::Null)?;
    host.call("bridge", json!([limits, codec, error_code, log_response, log_request]))
}

fn request_fields(tokens: Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let fields = ["agentId", "providerOptionsBody"];
    let references = host.call("requestFields", json!(fields))?;
    let mut extras = serde_json::Map::new();
    if !tokens.is_null() {
        extras.insert("maxTokens".into(), tokens);
    }
    for (field, reference) in fields.into_iter().zip(references.as_array().into_iter().flatten()) {
        if !reference.is_null() {
            extras.insert(field.into(), reference.clone());
        }
    }
    Ok(Value::Object(extras))
}

fn adapter_connect(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if matches!(input.as_str(), Some("prepare" | "stream")) {
        host.call("accounting", Value::Null)?;
    }
    let connection = host.call("connect", Value::Null)?;
    host.call(if input == "list" { "catalog" } else { "resolve" }, connection)
}

fn check_modalities(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    for modality in ["image", "document"] {
        if host.call("found", json!(modality))? == Value::Bool(true)
            && host.call("accepted", json!(modality))? == Value::Bool(false)
        {
            // The adapter reads displayName/model only while formatting
            // this failure. Standalone callers can supply the labels upfront.
            let names;
            let input = if input.is_null() {
                names = host.call("modalityNames", Value::Null)?;
                &names
            } else {
                input
            };
            let display = string(input.get(0));
            let model = string(input.get(1));
            return Err(Fault {
                code: Some("UNSUPPORTED_CONTENT"),
                ..Fault::new(
                    "ModelError",
                    format!("{display} model \"{model}\" does not accept {modality} input"),
                )
            });
        }
    }
    Ok(Value::Null)
}

fn request_tokens(host: &mut Host<'_>) -> Result<Value, Fault> {
    for layer in ["request", "model", "connection"] {
        let value = host.call("tokens", json!(layer))?;
        if !value.is_null() {
            return Ok(value);
        }
    }
    Ok(Value::Null)
}

fn request_body(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut body = host.call("serialize", Value::Null)?;
    for layer in ["route", "model", "agent"] {
        let overrides = host.call("layer", json!(layer))?;
        if !overrides.is_null() {
            body = host.call("merge", json!([body, overrides]))?;
        }
    }
    host.call("transform", body)
}

fn request_path(host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut path = host.call("base", Value::Null)?;
    for layer in ["route", "auth"] {
        let query = host.call("query", json!(layer))?;
        if !query.is_null() {
            path = host.call("append", json!([path, query]))?;
        }
    }
    Ok(path)
}

fn dialect(host: &mut Host<'_>) -> Result<Value, Fault> {
    let entries = host.call("entries", Value::Null)?;
    if entries.is_null() {
        return host.call("defaults", Value::Null);
    }
    let entries: Vec<_> = entries
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry.get(1).is_some_and(|value| !value.is_null()))
        .collect();
    host.call("apply", json!(entries))
}
