use super::{nonempty, trim_js};
use crate::model::{ModelErrorCode, WireError};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

// JavaScript's word boundaries are ASCII, while whitespace follows ECMAScript.
const WHITESPACE: &str =
    r"\x09-\x0d\x20\u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
static CONTENT_FILTER: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(&[
        r"\bcontent[\s_-]?(?:filter(?:ed|ing)?|policy(?:[\s_-]?violation)?)\b",
        r"\bresponsible[\s_-]?ai[\s_-]?policy\b",
    ])
});
fn compile(patterns: &[&str]) -> Option<Regex> {
    // Lowercasing ASCII separately avoids Unicode case folds such as Kelvin sign.
    let pattern = patterns
        .join("|")
        .replace(r"\b", r"(?-u:\b)")
        .replace(r"[\s_-]", &format!("[{WHITESPACE}_-]"))
        .replace(r"\s", &format!("[{WHITESPACE}]"));
    Regex::new(&pattern).ok()
}

fn matches(pattern: &Option<Regex>, text: &str) -> bool {
    pattern
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(&text.to_ascii_lowercase()))
}

pub fn is_content_filtered(detail: &str) -> bool {
    matches(&CONTENT_FILTER, detail)
}

pub fn error_code(status: f64, detail: &str) -> String {
    let code = match status {
        401.0 | 403.0 => ModelErrorCode::Auth,
        413.0 => ModelErrorCode::InvalidRequest,
        _ if crate::provider_http::taxonomy::quota(detail) => ModelErrorCode::Quota,
        429.0 => ModelErrorCode::RateLimit,
        400.0 | 422.0 if crate::provider_http::taxonomy::context(detail) => ModelErrorCode::ContextWindowExceeded,
        400.0 | 422.0 | 404.0 => ModelErrorCode::InvalidRequest,
        _ if status >= 500.0 => ModelErrorCode::Server,
        _ => return format!("HTTP_{}", super::number_text(status)),
    };
    code_text(code)
}

fn code_text(code: ModelErrorCode) -> String {
    json!(code).as_str().unwrap_or_default().to_owned()
}

#[derive(Serialize)]
pub struct ParsedError {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub detail: String,
}

pub fn parse_body(body: &str) -> ParsedError {
    let Ok(parsed) = super::parse_wire::<Value>(body) else {
        return ParsedError {
            message: None,
            detail: super::utf16::truncate(body, 2048),
        };
    };
    let error = parsed.get("error").unwrap_or(&parsed);
    let message = nonempty(error.get("message"))
        .or_else(|| nonempty(error.get("detail")))
        .or_else(|| nonempty(parsed.get("detail")));
    let description = nonempty(error.get("description")).or_else(|| nonempty(parsed.get("description")));
    let detail = joined([
        nonempty(error.get("code")),
        nonempty(error.get("type")),
        message,
        description,
    ]);
    ParsedError {
        message: with_description(message, description).or_else(|| nonempty(Some(error)).map(str::to_owned)),
        detail,
    }
}

pub fn stream_error(body: &Value, display_name: &str) -> WireError {
    let message = nonempty(body.get("message")).or_else(|| nonempty(body.get("detail")));
    let description = nonempty(body.get("description"));
    let code = body.get("code");
    let kind = nonempty(body.get("type"));
    let detail = joined([nonempty(code), kind, message, description, nonempty(Some(body))]);
    let label = code
        .filter(|code| code.is_number())
        .map(super::js_string)
        .or_else(|| nonempty(code).or(kind).map(str::to_owned));
    let text = with_description(message, description)
        .or_else(|| nonempty(Some(body)).map(str::to_owned))
        .unwrap_or_else(|| format!("{display_name} reported an error mid-stream"));
    let text = match label {
        Some(label) => format!("{text} ({label})"),
        None => text,
    };
    let code = if crate::provider_http::taxonomy::quota(&detail) {
        ModelErrorCode::Quota
    } else if crate::provider_http::taxonomy::context(&detail) {
        ModelErrorCode::ContextWindowExceeded
    } else if is_content_filtered(&detail) {
        ModelErrorCode::InvalidRequest
    } else {
        ModelErrorCode::Server
    };
    WireError::new(code, text).with_cause(
        "Error",
        if detail.is_empty() {
            "stream error".into()
        } else {
            detail
        },
    )
}

fn joined<const N: usize>(fields: [Option<&str>; N]) -> String {
    fields.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn with_description(message: Option<&str>, description: Option<&str>) -> Option<String> {
    match (message, description) {
        (Some(message), Some(description)) if message != description => Some(format!("{message}: {description}")),
        _ => message.or(description).map(str::to_owned),
    }
}

/// The host supplies its current time and platform date parser result.
pub fn retry_after(value: Option<&str>, parsed_date: Option<f64>, now: f64) -> Option<f64> {
    let trimmed = trim_js(value?);
    let delay = if !trimmed.is_empty() && trimmed.bytes().all(|digit| digit.is_ascii_digit()) {
        trimmed.parse::<f64>().ok()? * 1000.0
    } else {
        parsed_date? - now
    };
    (delay.is_finite() && delay > 0.0).then_some(delay)
}

pub fn request_id(headers: &Value) -> Option<&str> {
    ["request-id", "x-request-id", "x-requestid", "cf-ray"]
        .into_iter()
        .find_map(|header| nonempty(headers.get(header)))
}

pub fn http_error(failure: &Value) -> Value {
    let status = failure.get("status").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let body = failure.get("body").and_then(Value::as_str).unwrap_or_default();
    let name = failure.get("displayName").and_then(Value::as_str).unwrap_or_default();
    let headers = failure.get("headers").unwrap_or(&Value::Null);
    let parsed = parse_body(body);
    let status_text = super::number_text(status);
    let message = parsed.message.unwrap_or_else(|| {
        let origin = failure
            .get("origin")
            .and_then(Value::as_str)
            .map_or_else(String::new, |origin| format!(" from {origin}"));
        format!("{name} error (HTTP {status_text}){origin}")
    });
    let cause = if body.is_empty() {
        format!("HTTP {status_text}")
    } else {
        body.into()
    };
    let mut error = json!({
        "code": error_code(status, &parsed.detail),
        "message": message,
        "status": status,
        "cause": {"name":"Error","message":cause}
    });
    if let Some(error) = error.as_object_mut() {
        if let Some(id) = request_id(headers) {
            error.insert("requestId".into(), json!(id));
        }
        if let Some(delay) = retry_after(
            headers.get("retry-after").and_then(Value::as_str),
            failure.get("parsedDate").and_then(Value::as_f64),
            failure.get("now").and_then(Value::as_f64).unwrap_or_default(),
        ) {
            error.insert("providerRetryAfterMs".into(), json!(delay));
        }
    }
    error
}

pub fn transport_error(name: &str, message: Option<&str>, fallback: &str) -> WireError {
    let code = match name {
        "TimeoutError" => ModelErrorCode::Timeout,
        "AbortError" => ModelErrorCode::Aborted,
        _ => ModelErrorCode::Transport,
    };
    WireError::new(code, message.unwrap_or(fallback))
}
