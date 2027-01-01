use crate::model::{ModelErrorCode, WireError};
use crate::provider_http::taxonomy;
use crate::wire::codec::{js_string, string};
use serde_json::Value;

pub(super) fn stream_error(event: &Value, display_name: &str) -> WireError {
    let error = event.get("error").unwrap_or(&Value::Null);
    let kind = string(error, "type");
    let detail = ["type", "message"]
        .into_iter()
        .filter_map(|key| error.get(key))
        .map(|value| {
            if value.is_null() {
                String::new()
            } else {
                js_string(value)
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let message = error
        .get("message")
        .filter(|value| !value.is_null())
        .map_or_else(|| format!("{display_name} reported a stream error"), js_string);
    WireError::new(classify(kind, &detail), message)
}

fn classify(kind: Option<&str>, detail: &str) -> ModelErrorCode {
    match kind {
        Some("overloaded_error") => ModelErrorCode::Server,
        Some("authentication_error" | "permission_error") => ModelErrorCode::Auth,
        _ if taxonomy::quota(detail) => ModelErrorCode::Quota,
        Some("rate_limit_error") => ModelErrorCode::RateLimit,
        Some("api_error") => ModelErrorCode::Server,
        _ if taxonomy::context(detail) => ModelErrorCode::ContextWindowExceeded,
        _ => ModelErrorCode::InvalidRequest,
    }
}
