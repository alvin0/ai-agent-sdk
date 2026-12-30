//! Gemini generation policy and the batch embedding endpoint.

pub(crate) mod embedding;

use crate::{
    provider_family,
    provider_http::policy::{Fault, Host},
};
use serde_json::{Value, json};

pub(crate) fn policy(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "generation" => {
            let store = host.call("get", json!("store"))?;
            let dialect = if store.is_null() {
                json!({})
            } else {
                json!({ "store": store })
            };
            provider_family::generation("gemini", dialect, host)
        }
        "embeddingConnection" => {
            let mut config = serde_json::Map::new();
            for key in [
                "baseUrl",
                "allowInsecureHttp",
                "requestTimeoutMs",
                "maxRequestBytes",
                "maxResponseBytes",
                "maxResponseChunks",
                "maxErrorBodyBytes",
                "requestLoggerTimeoutMs",
                "fetch",
            ] {
                let value = host.call("get", json!(key))?;
                if !value.is_null() {
                    config.insert(key.into(), value);
                }
            }
            config
                .entry("baseUrl")
                .or_insert_with(|| json!(crate::provider_family::constants::GEMINI_BASE_URL));
            Ok(Value::Object(config))
        }
        _ => embedding::policy(operation, input),
    }
}

pub async fn credential(
    host: &impl crate::io::Host,
    signal: &crate::io::AbortSignal,
    input: &Value,
) -> Result<Value, Value> {
    if let Some(reason) = signal.reason() {
        return Err(reason);
    }
    let key = match input.get("value") {
        Some(value) => value.clone(),
        None => signal
            .race(host.call("resolveCredential", Value::Null, signal))
            .await
            .map_err(|error| match error {
                crate::io::HostError::Callback(value) | crate::io::HostError::Aborted(value) => value,
                error => Fault::new("Error", error.to_string()).task_value(),
            })?,
    };
    let input = json!([key, "Gemini", "the `apiKey` option"]);
    let key = crate::provider_http::policy::dispatch("credential", &input, &mut |_, _| Ok(Value::Null))
        .map_err(Fault::task_value)?;
    Ok(json!({ "x-goog-api-key": key }))
}
