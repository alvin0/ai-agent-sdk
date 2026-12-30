use super::{array, http, image_model, include, text, uuid};
use crate::io::{AbortController, AbortSignal, Host};
use crate::provider_http::policy::Fault;
use serde_json::{Value, json};

const RESERVED: &[&str] = &[
    "project",
    "model",
    "requestId",
    "requestType",
    "userAgent",
    "request",
    "sessionId",
];

pub(super) fn check_body(body: &Value) -> Result<Value, Fault> {
    if RESERVED.iter().any(|field| body.get(*field).is_some()) {
        return Err(Fault::sdk(
            "INVALID_REQUEST",
            "Antigravity routing and session fields are provider-owned",
        ));
    }
    Ok(Value::Null)
}

pub(super) const IMAGE_LIMIT: usize = 12 * 1_048_576;

pub(super) fn stream_limit(input: &Value) -> Value {
    if let Some(limit) = input.get("limit") {
        return json!({ "maxSseEventChars": limit });
    }
    if let Some(model) = input.get("model").and_then(Value::as_str)
        && (image_model(model)
            || array(input, "models")
                .iter()
                .find(|entry| text(entry, "id") == model)
                .is_some_and(|entry| array(entry, "outputModalities").iter().any(|value| value == "image")))
    {
        return json!({ "maxSseEventChars": IMAGE_LIMIT });
    }
    json!({})
}

pub(super) async fn connection(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let options = input.get("options").unwrap_or(&Value::Null);
    let timeout = http::timeout(options).ok_or_else(|| Fault::type_error("Invalid requestTimeoutMs").task_value())?;
    let controller = AbortController::child(signal);
    let bounded = controller.signal();
    match crate::provider_http::race(connect(host, &bounded, input, options), host.sleep(timeout, &bounded)).await {
        Ok(result) => result,
        Err(Ok(())) => {
            let error = Fault::new("TimeoutError", "The operation was aborted due to timeout").task_value();
            controller.abort(error.clone());
            Err(error)
        }
        Err(Err(error)) => Err(super::host_error(error)),
    }
}

async fn connect(host: &impl Host, signal: &AbortSignal, input: &Value, options: &Value) -> Result<Value, Value> {
    use super::oauth::call;
    call(host, signal, "headers", Value::Null).await?;
    let file = call(host, signal, "credentials", Value::Null).await?;
    let access = file.get("tokens").map_or("", |tokens| text(tokens, "access_token"));
    let headers = http::headers(access, options)
        .into_iter()
        .map(|(key, value)| (key, json!(value)))
        .collect::<serde_json::Map<String, Value>>();
    let models = call(host, signal, "catalog", file.clone()).await?;
    let session = match input.get("sessionId").filter(|value| !value.is_null()) {
        Some(session) => session.clone(),
        None => json!(uuid(host).map_err(super::host_error)?),
    };
    let mut stream = json!({ "models": models });
    include(&mut stream, "model", input.get("model"));
    include(&mut stream, "limit", options.get("maxSseEventChars"));
    Ok(
        json!({ "projectId": file.get("projectId"), "headers": headers, "sessionId": session,
        "streamLimits": stream_limit(&stream),
        "streamIdleTimeoutMs": options.get("streamIdleTimeoutMs").filter(|value| !value.is_null())
            .cloned().unwrap_or_else(|| json!(300_000)) }),
    )
}

pub(super) fn envelope(input: &Value) -> Value {
    let mut request = input.get("body").cloned().unwrap_or_else(|| json!({}));
    include(&mut request, "sessionId", input.get("sessionId"));
    json!({ "project": input.get("projectId"), "model": input.get("model"), "requestType": "agent",
        "userAgent": "antigravity", "requestId": format!("agent-{}", text(input, "uuid")), "request": request })
}

pub(super) fn cache(input: &Value) -> Value {
    let key = format!("{}:{}", text(input, "projectId"), text(input, "refreshToken"));
    let existing = input.get("cache").unwrap_or(&Value::Null);
    let valid = text(existing, "key") == key
        && existing
            .get("expiresAt")
            .and_then(Value::as_f64)
            .zip(input.get("now").and_then(Value::as_f64))
            .is_some_and(|(expires, now)| expires > now);
    json!({ "key": key, "valid": valid,
        "expiresAt": input.get("now").and_then(Value::as_f64).unwrap_or_default() + 60_000.0 })
}
