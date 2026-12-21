use super::{http, image_model, include, object, raw_text, text};
use crate::io::{AbortSignal, Host, HttpRequest};
use crate::provider_http::policy::Fault;
use serde_json::{Value, json};

pub(super) fn shape(value: &Value) -> Result<Value, Fault> {
    let models = object(value)?
        .as_object()
        .ok_or_else(|| Fault::sdk("MALFORMED_RESPONSE", "Antigravity returned an invalid object"))?;
    if models.len() > 1024 {
        return Err(Fault::sdk(
            "MALFORMED_RESPONSE",
            "Antigravity catalog exceeds 1024 models",
        ));
    }
    let mut result = Vec::new();
    for (id, value) in models {
        let model = object(value)?;
        if model.get("isInternal") == Some(&Value::Bool(true)) || model.get("disabled") == Some(&Value::Bool(true)) {
            continue;
        }
        let modalities = if image_model(id) {
            json!(["text", "image"])
        } else {
            json!(["text"])
        };
        let mut entry = json!({ "id": id, "outputModalities": modalities, "nativeTools": [] });
        include(
            &mut entry,
            "name",
            raw_text(model, "displayName").map(|name| json!(name)).as_ref(),
        );
        let context = token_limit(model.get("maxTokens"));
        let output = token_limit(model.get("maxOutputTokens")).filter(|output| context.is_none_or(|c| *output < c));
        include(&mut entry, "contextWindow", context.map(|limit| json!(limit)).as_ref());
        include(&mut entry, "maxTokens", output.map(|limit| json!(limit)).as_ref());
        result.push(entry);
    }
    Ok(json!(result))
}

fn token_limit(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_u64)
        .filter(|limit| (1..=9_007_199_254_740_991).contains(limit))
}

pub(super) async fn discover(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let options = input.get("options").unwrap_or(&Value::Null);
    let base = http::base_url(options).map_err(Fault::task_value)?;
    let request = HttpRequest {
        url: format!("{base}/v1internal:fetchAvailableModels"),
        method: "POST".into(),
        headers: http::headers(text(input, "accessToken"), options),
        body: Some(json!({ "project": input.get("projectId") }).to_string().into_bytes()),
    };
    let result = http::request_json(host, signal, options, request).await?;
    shape(result.get("models").unwrap_or(&Value::Null)).map_err(Fault::task_value)
}
