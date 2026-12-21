//! Shared configuration policy for provider facades.

pub(crate) mod constants;

use self::constants::{ANTHROPIC_BASE_URL, GEMINI_BASE_URL};
use crate::provider_http::policy::{Fault, Host};
use serde_json::{Map, Value, json};

pub(crate) fn generation(provider: &str, dialect: Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let (name, base, header) = match provider {
        "anthropic" => ("Anthropic", ANTHROPIC_BASE_URL, "x-api-key"),
        _ => ("Gemini", GEMINI_BASE_URL, "x-goog-api-key"),
    };
    let display = host.call("get", json!("displayName"))?;
    let base_url = host.call("get", json!("baseUrl"))?;
    let bearer = host.call("value", json!("authHeader"))? == "bearer";
    let credential = host.call("get", json!("apiKey"))?;
    let auth = if bearer {
        json!({ "kind": "bearer", "token": credential, "label": "the `apiKey` option" })
    } else {
        json!({ "kind": "header", "name": header, "value": credential, "label": "the `apiKey` option" })
    };
    let mut result = Map::from_iter([
        (
            "displayName".into(),
            if display.is_null() { json!(name) } else { display },
        ),
        (
            "baseUrl".into(),
            if base_url.is_null() { json!(base) } else { base_url },
        ),
        ("auth".into(), auth),
        ("dialect".into(), dialect),
    ]);
    for field in [
        "models",
        "defaultMaxTokens",
        "defaultContextWindow",
        "streamIdleTimeoutMs",
        "allowInsecureHttp",
        "headers",
        "path",
        "query",
        "body",
        "transformRequest",
        "requestTimeoutMs",
        "maxRequestBytes",
        "maxResponseBytes",
        "maxResponseChunks",
        "maxSseEvents",
        "maxSseEventChars",
        "maxErrorBodyBytes",
        "requestLoggerTimeoutMs",
        "fetch",
        "retryPolicy",
        "requestLogger",
        "responseLogger",
    ] {
        let value = host.call("get", json!(field))?;
        if !value.is_null() {
            result.insert(field.into(), value);
        }
    }
    Ok(Value::Object(result))
}

pub(crate) fn default_model(input: &Value) -> Result<Value, Fault> {
    let routes = input.get("routes").and_then(Value::as_array);
    if routes.is_none_or(|routes| routes.len() != 1) {
        let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
        return Err(Fault::type_error(format!(
            "A string defaultModel requires exactly one {name} route"
        )));
    }
    Ok(json!({ "provider": routes.and_then(|routes| routes.first()), "id": input.get("model") }))
}

pub(crate) fn runtime_plugin(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if input == &Value::Bool(true) {
        return Ok(json!(true));
    }
    let credential = host.call("credential", Value::Null)?;
    Ok(json!(
        credential.get("function") != Some(&Value::Bool(true)) || credential.get("marked") == Some(&Value::Bool(true))
    ))
}
