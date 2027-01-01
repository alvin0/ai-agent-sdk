use super::{nonempty, positive_integer, sdk, text};
use crate::provider_http::policy::Fault;
use serde_json::{Value, json};

fn malformed(message: impl Into<String>) -> Fault {
    sdk("COPILOT_CATALOG_MALFORMED", message)
}

pub(super) fn parse(raw: &str) -> Result<Value, Fault> {
    let value: Value = crate::service_reply::Reply::Catalog
        .host(raw)
        .map_err(|_| malformed("Copilot model catalog is not valid JSON"))?;
    if !value.is_object() {
        return Err(malformed("Copilot model catalog must be a JSON object"));
    }
    Ok(value)
}

pub(super) fn partition(body: &Value, max: f64) -> Result<Value, Fault> {
    let data = body
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("Copilot model catalog `data` must be an array"))?;
    if data.len() as f64 > max {
        return Err(malformed(format!(
            "Copilot model catalog exceeds the {max}-model limit"
        )));
    }
    let (mut generation, mut embedding, mut omitted) = (Vec::new(), Vec::new(), Vec::new());
    for entry in data {
        let id = text(entry.get("id"));
        let capabilities = entry.get("capabilities");
        match (id, text(capabilities.and_then(|value| value.get("type")))) {
            ("", _) => omitted.push(json!({ "id": id, "reason": "model-id-missing" })),
            (_, "chat") => generation.push(generation_model(id, entry, capabilities)),
            (_, "embeddings") => embedding.push(embedding_model(id, entry, capabilities)),
            _ => omitted.push(json!({ "id": id, "reason": "capability-type-unrecognized" })),
        }
    }
    Ok(json!({ "generation": generation, "embedding": embedding, "omitted": omitted }))
}

fn generation_model(id: &str, entry: &Value, capabilities: Option<&Value>) -> Value {
    let limits = capabilities.and_then(|value| value.get("limits"));
    let supports = capabilities.and_then(|value| value.get("supports"));
    let mut model = base_model(id, entry);
    capacity(&mut model, limits, "max_context_window_tokens", "contextWindow");
    capacity(&mut model, limits, "max_output_tokens", "maxTokens");
    if entry.get("vision").and_then(Value::as_bool) == Some(true)
        || supports.and_then(|value| value.get("vision")).and_then(Value::as_bool) == Some(true)
    {
        put(&mut model, "inputModalities", json!(["text", "image"]));
    }
    let mut result = json!({ "model": model });
    if let Some(endpoint) = declared_endpoint(supports, entry.get("supported_endpoints")) {
        put(&mut result, "declaredEndpoint", json!(endpoint));
    }
    result
}

fn embedding_model(id: &str, entry: &Value, capabilities: Option<&Value>) -> Value {
    let limits = capabilities.and_then(|value| value.get("limits"));
    let mut model = base_model(id, entry);
    if let Some(family) = nonempty(capabilities.and_then(|value| value.get("family"))) {
        put(&mut model, "family", json!(family));
    }
    capacity(&mut model, limits, "max_context_window_tokens", "maxInputTokens");
    capacity(&mut model, limits, "max_inputs", "maxInputs");
    if let Some(dimensions) = capabilities
        .and_then(|value| value.pointer("/supports/dimensions"))
        .and_then(Value::as_bool)
    {
        put(&mut model, "supportsDimensions", json!(dimensions));
    }
    model
}

fn base_model(id: &str, entry: &Value) -> Value {
    let mut model = json!({ "id": id });
    if let Some(name) = nonempty(entry.get("name")) {
        put(&mut model, "name", json!(name));
    }
    model
}

fn capacity(model: &mut Value, limits: Option<&Value>, wire: &str, field: &str) {
    if let Some(limit) = positive_integer(limits.and_then(|value| value.get(wire))) {
        put(model, field, json!(limit));
    }
}

fn declared_endpoint(supports: Option<&Value>, endpoints: Option<&Value>) -> Option<&'static str> {
    if let Some(responses) = supports
        .and_then(|value| value.get("responses"))
        .and_then(Value::as_bool)
    {
        return Some(if responses { "responses" } else { "chat-completions" });
    }
    let endpoints = endpoints.and_then(Value::as_array)?;
    if endpoints.iter().any(|value| value.as_str() == Some("/responses")) {
        Some("responses")
    } else if endpoints
        .iter()
        .any(|value| value.as_str() == Some("/chat/completions"))
    {
        Some("chat-completions")
    } else {
        None
    }
}

pub(super) fn put(value: &mut Value, key: &str, field: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.to_owned(), field);
    }
}
