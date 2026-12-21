//! Shared limits, deadlines and errors for the Codex usage and Images endpoints.
use super::positive_integer;
use crate::provider_http::policy::{Fault, Host as PolicyHost, string};
use serde_json::{Value, json};

pub(super) fn limits(image: bool, host: &mut PolicyHost<'_>) -> Result<Value, Fault> {
    let owner = if image { "Images" } else { "usage" };
    let setting = |host: &mut PolicyHost<'_>, name: &str, default: u64| {
        let input = host.call("option", json!(name))?;
        let value = if input.is_null() { json!(default) } else { input };
        positive_integer(&json!([value, format!("{owner} {name}"), "Codex"]))
    };
    let timeout = setting(host, "timeoutMs", if image { 180_000 } else { 30_000 })?;
    if image && timeout.as_u64().is_some_and(|value| value > 2_147_483_647) {
        return Err(Fault::range("Codex Images timeoutMs exceeds the supported timer range"));
    }
    let bytes = setting(host, "maxBytes", if image { 32 * 1024 * 1024 } else { 256 * 1024 })?;
    Ok(json!({ "timeoutMs": timeout, "maxBytes": bytes, "maxChunks": if image { 100_000 } else { 10_000 } }))
}

pub(super) fn failure(input: &Value) -> Value {
    let image = input.get("image") == Some(&Value::Bool(true));
    let kind = if image { "CodexImageError" } else { "CodexUsageError" };
    let prefix = if image { "CODEX_IMAGE" } else { "CODEX_USAGE" };
    let name = if image { "Codex Images" } else { "Codex usage" };
    let status = input.get("status").and_then(Value::as_u64);
    let stage = string(input.get("stage"));
    let (code, message) = match stage {
        "timeout" => ("TIMEOUT", format!("{name} request timed out")),
        "redirect" if image => ("REDIRECT", "Codex Images refused a redirect".into()),
        "redirect" => (
            "REDIRECT",
            "Codex usage request was redirected; refusing to follow it".into(),
        ),
        "http" if image && status == Some(403) => (
            "FORBIDDEN",
            concat!(
                "Codex Images access was forbidden for this connection; ",
                "successful Codex chat does not establish Images access"
            )
            .into(),
        ),
        "http" if !image && matches!(status, Some(401 | 403)) => (
            "UNAUTHORIZED",
            format!(
                "{name} request was rejected (HTTP {}); sign in again",
                status.unwrap_or_default()
            ),
        ),
        "http" => (
            if status == Some(401) { "UNAUTHORIZED" } else { "HTTP" },
            format!("{name} request failed (HTTP {})", status.unwrap_or_default()),
        ),
        "body" if input.get("range") == Some(&Value::Bool(true)) => (
            "TOO_LARGE",
            if image {
                "Codex Images response exceeded its byte or chunk limit".into()
            } else {
                string(input.get("message")).into()
            },
        ),
        "body"
            if input.get("syntax") == Some(&Value::Bool(true))
                || (input.get("typeError") == Some(&Value::Bool(true))
                    && string(input.get("message")).starts_with(&format!("{name} response"))) =>
        {
            ("MALFORMED", format!("{name} response was not a JSON object"))
        }
        "body" => return Value::Null,
        _ => ("NETWORK", format!("{name} request failed before a complete response")),
    };
    let status = status.filter(|_| !image || matches!(stage, "http" | "redirect"));
    json!({ "endpointProviderError": true, "type": kind, "message": message,
        "code": format!("{prefix}_{code}"), "status": status })
}
