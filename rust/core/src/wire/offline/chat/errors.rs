//! Chat errors for custom HTTP transports.
use super::WireError;
use crate::{model::ErrorCause, provider_http::call::http_date_ms, wire::chat};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

/// Provider error codes can be symbolic or numeric.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ErrorCode {
    /// Symbolic code.
    Name(String),
    /// Numeric code.
    Number(i64),
}
record!(WireErrorBody {} {
    r#type: String, code: ErrorCode, message: String, detail: String, description: String, param: String
});

/// A structured or text error returned by the provider.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StreamError {
    /// Structured error fields.
    Body(WireErrorBody),
    /// Plain error string.
    Text(String),
}
record!(WireErrorResponse {} { error: StreamError });

/// Facts from a failed HTTP response.
pub struct ChatCompletionsHttpFailure {
    /// Numeric HTTP status.
    pub status: u16,
    /// Raw response text, empty if unavailable.
    pub body: String,
    /// Response headers with case-insensitive names.
    pub headers: BTreeMap<String, String>,
    /// Provider label for diagnostics.
    pub display_name: String,
    /// Request URL, omitted by default. Only the origin is shown.
    pub url: Option<String>,
}

/// Classified HTTP error with provider diagnostics.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpError {
    /// SDK code or HTTP_<status> for an unclassified status.
    pub code: String,
    /// Provider detail or HTTP fallback.
    pub message: String,
    /// Raw provider error cause.
    pub cause: ErrorCause,
    /// Request id, if returned.
    pub request_id: Option<String>,
    /// Server delay in milliseconds, if positive.
    pub provider_retry_after_ms: Option<f64>,
    /// Original HTTP status.
    #[serde(skip)]
    pub status: u16,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HttpError {}

fn normalized(headers: &BTreeMap<String, String>) -> Value {
    Value::Object(
        headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), json!(v)))
            .collect(),
    )
}

fn millis(now: SystemTime) -> Value {
    json!(
        now.duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    )
}

/// Classify a status. Use empty detail if no provider text is available.
pub fn error_code(status: u16, detail: &str) -> String {
    chat::error_code(status.into(), detail)
}

/// Resolve Retry-After seconds or HTTP date relative to the supplied clock.
pub fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let parsed = json!(http_date_ms(value.trim())).as_f64();
    let ms = chat::retry_after(Some(value), parsed, millis(now).as_f64()?)?;
    Duration::try_from_secs_f64(ms / 1000.0).ok()
}

/// Extract the preferred request id, if present.
pub fn request_id(headers: &BTreeMap<String, String>) -> Option<String> {
    chat::request_id(&normalized(headers)).map(str::to_owned)
}

/// Decode a failed response with an explicit clock for deterministic replay.
pub fn http_error_with_origin(
    failure: &ChatCompletionsHttpFailure,
    now: SystemTime,
    origin: Option<&str>,
) -> serde_json::Result<HttpError> {
    let headers = normalized(&failure.headers);
    let parsed = headers
        .get("retry-after")
        .and_then(Value::as_str)
        .and_then(|s| http_date_ms(s.trim()));
    let value = chat::http_error(&json!({
        "status":failure.status, "body":failure.body, "headers":headers, "displayName":failure.display_name,
        "parsedDate":parsed, "now":millis(now), "origin":origin,
    }));
    let mut error: HttpError = serde_json::from_value(value)?;
    error.status = failure.status;
    Ok(error)
}

/// Classify a structured or plain error received during SSE translation.
pub fn stream_error(body: &StreamError, display_name: &str) -> WireError {
    chat::stream_error(&json!(body), display_name)
}
