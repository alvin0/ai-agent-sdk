use super::{catalog, exchange, integer, number, text};
use crate::{
    io::{AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse, ReadChunk},
    provider_http::{race, setup_error},
};
use serde_json::{Value, json};

pub(super) async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let mut result = if input.get("device").is_some() {
        super::oauth::run(host, signal, input).await
    } else {
        dispatch(host, signal, input).await
    };
    if let Err(error) = &mut result
        && error.get("type").is_some()
    {
        catalog::put(error, "copilotError", Value::Bool(true));
    }
    result
}

pub(super) async fn dispatch(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let request = input.get("request").cloned().unwrap_or_default();
    let mut request: HttpRequest = serde_json::from_value(request)
        .map_err(|error| json!({ "type": "TypeError", "message": error.to_string() }))?;
    request.body = super::oauth::request_body(input).map(String::into_bytes);
    execute(host, signal, input, request).await
}

pub(super) async fn execute(
    host: &impl Host,
    signal: &AbortSignal,
    input: &Value,
    request: HttpRequest,
) -> Result<Value, Value> {
    let operation = text(input.get("operation"));
    let mode = text(input.get("mode"));
    let timeout = limit(input, "requestTimeoutMs", 30_000)?;
    let response = match race(signal.race(host.fetch(request, signal)), host.sleep(timeout, signal)).await {
        Ok(Ok(response)) => response,
        Ok(Err(error)) | Err(Err(error)) => return Err(fetch_error(error, operation, input)),
        Err(Ok(())) => return Err(fetch_error(HostError::Timeout, operation, input)),
    };
    let status = response.status;
    if mode != "read" && mode != "readError" && (300..400).contains(&status) {
        return Err(redirect(operation));
    }
    if mode == "fetch" {
        return Ok(Value::Null);
    }
    if mode == "readError" {
        let mut body = response.body;
        let max = usize::try_from(limit(input, "maxResponseBytes", 1_048_576)?).unwrap_or(usize::MAX);
        return crate::provider_http::failure::read_error(&mut body, max, signal)
            .await
            .map(|body| json!(body))
            .map_err(effect_error);
    }
    let ok = (200..300).contains(&status);
    if !ok && mode.is_empty() && operation == "model catalog" {
        return catalog::partition(&json!({ "data": [] }), f64::INFINITY).map_err(fault_value);
    }

    let body = race(signal.race(read(response, input)), host.sleep(timeout, signal)).await;
    let body = match body {
        Ok(Ok(body)) => body,
        Ok(Err(error)) | Err(Err(error)) => Err(effect_error(error)),
        Err(Ok(())) => Err(timeout_error()),
    };
    if mode == "read" {
        return body.map(|body| json!(body));
    }
    match operation {
        "model catalog" => {
            let parsed = catalog::parse(&body?).map_err(fault_value)?;
            catalog::partition(&parsed, number(input.get("maxModels"))).map_err(fault_value)
        }
        "token exchange" if ok => exchange::parse(&body?),
        "token exchange" => {
            let redacted = body.ok().map(|body| exchange::redact(&body, input.get("secrets")));
            Err(exchange::status(status, text(input.get("hostname")), redacted))
        }
        _ => body
            .map(|body| json!({ "ok": ok, "status": status, "body": body }))
            .map_err(|mut error| {
                catalog::put(&mut error, "stage", json!("body"));
                error
            }),
    }
}

async fn read<B: ByteStream>(mut response: HttpResponse<B>, input: &Value) -> Result<Result<String, Value>, HostError> {
    let bytes = match limit(input, "maxResponseBytes", 1_048_576) {
        Ok(bytes) => bytes,
        Err(error) => return Ok(Err(error)),
    };
    let chunks = match limit(input, "maxResponseChunks", 10_000) {
        Ok(chunks) => chunks,
        Err(error) => return Ok(Err(error)),
    };
    if declared_size(&response.headers).is_some_and(|length| length > bytes as f64) {
        return Ok(Err(range_error(format!(
            "Copilot HTTP response exceeds the {bytes}-byte limit"
        ))));
    }
    let mut body = Vec::new();
    let mut seen = 0_u64;
    loop {
        let max_empty = chunks.saturating_sub(seen).saturating_add(1).min(1024);
        let Some(chunk) = response
            .body
            .next_chunk_run(usize::try_from(max_empty).unwrap_or(1024))
            .await?
        else {
            break;
        };
        match chunk {
            ReadChunk::Empty(count) => seen = seen.saturating_add(u64::try_from(count).unwrap_or(u64::MAX)),
            ReadChunk::Bytes(chunk) => {
                seen = seen.saturating_add(1);
                if u64::try_from(body.len().saturating_add(chunk.len())).unwrap_or(u64::MAX) > bytes {
                    return Ok(Err(resource_error()));
                }
                body.extend(chunk);
            }
        }
        if seen > chunks {
            return Ok(Err(resource_error()));
        }
    }
    let body = body.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&body);
    Ok(Ok(String::from_utf8_lossy(body).into_owned()))
}

fn limit(input: &Value, field: &str, default: u64) -> Result<u64, Value> {
    input
        .get(field)
        .map_or(Ok(default), |value| integer(Some(value), field).map_err(fault_value))
}

fn declared_size(headers: &[(String, String)]) -> Option<f64> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<f64>().ok())
        .filter(|length| length.is_finite())
}

fn timeout_error() -> Value {
    json!({ "type": "TimeoutError", "message": "The operation was aborted due to timeout" })
}

pub(crate) const REDIRECT_SUFFIX: &str = " rejected a redirect before following it";
fn redirect(operation: &str) -> Value {
    json!({ "type": "AgentSdkError", "code": "COPILOT_REDIRECT_REJECTED",
        "message": format!("Copilot {operation}{REDIRECT_SUFFIX}") })
}

fn resource_error() -> Value {
    range_error("Copilot HTTP response exceeds its configured resource limit")
}

fn range_error(message: impl Into<String>) -> Value {
    json!({ "type": "RangeError", "message": message.into() })
}

fn fault_value(fault: impl serde::Serialize) -> Value {
    json!(fault)
}

pub(super) fn effect_error(error: HostError) -> Value {
    match error {
        HostError::Network(cause) => cause,
        error => setup_error(error),
    }
}

fn fetch_error(error: HostError, operation: &str, input: &Value) -> Value {
    match error {
        HostError::Redirect(_) => redirect(operation),
        HostError::Aborted(reason) => reason,
        HostError::Network(ref cause)
            if matches!(
                text(cause.get("code")),
                "COPILOT_REDIRECT_REJECTED" | "COPILOT_ENDPOINT_ORIGIN_INVALID"
            ) || cause.get("name").and_then(Value::as_str) == Some("RangeError") =>
        {
            effect_error(error)
        }
        error if operation == "token exchange" && input.get("mode").is_none() => {
            let cause = if error == HostError::Timeout {
                timeout_error()
            } else {
                effect_error(error)
            };
            exchange::transport(text(input.get("hostname")), cause)
        }
        HostError::Timeout => timeout_error(),
        error => effect_error(error),
    }
}
