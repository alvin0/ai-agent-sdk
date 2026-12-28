use crate::io::{AbortSignal, ByteStream, Host, HostError, HttpResponse};
use serde_json::{Value, json};

use super::session::{Endpoint, Session};

pub(super) fn error(code: &str, message: impl Into<String>) -> Value {
    json!({"providerHttpError": true, "code": code, "message": message.into()})
}

pub(super) fn host_failure(failure: HostError, fallback: String) -> Value {
    match failure {
        HostError::Redirect(status) => {
            let mut result = error("HTTP_REDIRECT_REJECTED", failure.to_string());
            if let Some(status) = status {
                crate::provider_http::put(&mut result, "status", json!(status));
            }
            result
        }
        HostError::Callback(cause) | HostError::Network(cause) => {
            let evidence = cause.get("providerFailure");
            let code = evidence
                .and_then(|value| value.get("code"))
                .and_then(Value::as_str)
                .unwrap_or("TRANSPORT");
            let mut result = error(code, fallback);
            if let Some(status) = evidence.and_then(|value| value.get("status")) {
                crate::provider_http::put(&mut result, "status", status.clone());
            }
            crate::provider_http::put(&mut result, "cause", cause);
            crate::provider_http::put(&mut result, "normalize", json!(true));
            result
        }
        HostError::Aborted(cause) => {
            let mut result = error("ABORTED", fallback);
            crate::provider_http::put(&mut result, "cause", cause);
            result
        }
        HostError::Timeout => error("TIMEOUT", fallback),
        HostError::Other(message) => {
            let mut result = error("TRANSPORT", fallback);
            crate::provider_http::put(&mut result, "cause", json!({"name": "Error", "message": message}));
            result
        }
    }
}

pub(super) fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub(super) fn request_id(headers: &[(String, String)]) -> Option<&str> {
    ["request-id", "x-request-id", "x-requestid", "cf-ray"]
        .into_iter()
        .find_map(|name| header(headers, name).filter(|value| !value.is_empty()))
}

pub(super) async fn http_failure<H: Host>(
    session: &Session<'_, H>,
    endpoint: &Endpoint,
    response: HttpResponse<H::Body>,
    signal: &AbortSignal,
) -> Value {
    let host = session.host;
    let request = &session.request;
    let HttpResponse {
        status,
        headers,
        mut body,
    } = response;
    let raw = read_error(&mut body, request.max_error_body_bytes, signal)
        .await
        .unwrap_or_default();
    drop(body);
    let (message, detail) = parse(&raw);
    let default_code = code(status, &detail);
    let code = if request.error_code {
        match host
            .call("errorCode", json!({"status":status, "detail":detail}), signal)
            .await
        {
            Ok(value) => value.as_str().map_or(default_code, str::to_owned),
            Err(cause) => {
                return host_failure(
                    cause,
                    format!("{} request to {} failed", request.display_name, endpoint.origin),
                );
            }
        }
    } else {
        default_code
    };
    let fallback = || {
        format!(
            "{} error (HTTP {status}) from {}",
            request.display_name, endpoint.origin
        )
    };
    let mut result = error(&code, message.unwrap_or_else(fallback));
    crate::provider_http::put(&mut result, "status", json!(status));
    let cause = if raw.is_empty() { format!("HTTP {status}") } else { raw };
    crate::provider_http::put(&mut result, "cause", json!({"name": "Error", "message": cause}));
    if let Some(id) = request_id(&headers) {
        crate::provider_http::put(&mut result, "requestId", json!(id));
    }
    if let Some(value) = header(&headers, "retry-after")
        && let Some(delay) = retry_after(host, value.trim(), signal).await
    {
        crate::provider_http::put(&mut result, "providerRetryAfterMs", json!(delay));
    }
    result
}

async fn retry_after(host: &impl Host, value: &str, signal: &AbortSignal) -> Option<f64> {
    let delay = if value.bytes().all(|byte| byte.is_ascii_digit()) {
        value.parse::<f64>().ok()? * 1000.0
    } else {
        let parsed = host.call("parseDate", json!(value), signal).await.ok()?;
        parsed.as_f64()? - host.now_ms()
    };
    (delay.is_finite() && delay > 0.0).then_some(delay)
}

pub(crate) async fn read_error(
    body: &mut impl ByteStream,
    max: usize,
    signal: &AbortSignal,
) -> Result<String, HostError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = signal.race(body.next_chunk()).await? {
        let remaining = max.saturating_sub(bytes.len());
        bytes.extend(chunk.iter().take(remaining));
        if chunk.len() > remaining || remaining == 0 {
            return Ok(format!("{}\n[error body truncated at {max} bytes]", text(&bytes)));
        }
    }
    Ok(text(&bytes))
}

pub(super) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned()
}

fn nonempty<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|value| !value.is_empty())
}

pub(super) fn parse(raw: &str) -> (Option<String>, String) {
    let Ok(parsed) = crate::js_json_utf16::from_host::<Value>(raw) else {
        return (None, raw.chars().take(2048).collect());
    };
    let error = parsed.get("error").unwrap_or(&parsed);
    let message = nonempty(error, "message")
        .or_else(|| nonempty(error, "detail"))
        .or_else(|| nonempty(&parsed, "detail"));
    let description = nonempty(error, "description").or_else(|| nonempty(&parsed, "description"));
    let detail = [nonempty(error, "code"), nonempty(error, "type"), message, description]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let message = match (message, description) {
        (Some(message), Some(description)) if message != description => Some(format!("{message}: {description}")),
        (message, description) => message
            .or(description)
            .or_else(|| error.as_str().filter(|value| !value.is_empty()))
            .map(str::to_owned),
    };
    (message, detail)
}

pub(super) fn code(status: u16, detail: &str) -> String {
    match status {
        401 | 403 => "AUTH".into(),
        413 => "INVALID_REQUEST".into(),
        _ if super::taxonomy::quota(detail) => "QUOTA".into(),
        429 => "RATE_LIMIT".into(),
        400 | 422 if super::taxonomy::context(detail) => "CONTEXT_WINDOW_EXCEEDED".into(),
        400 | 404 | 422 => "INVALID_REQUEST".into(),
        500.. => "SERVER".into(),
        _ => format!("HTTP_{status}"),
    }
}
