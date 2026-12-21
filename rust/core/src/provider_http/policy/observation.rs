use super::string;
use serde_json::{Value, json};

const SAFE_TYPES: &[&str] = &[
    "AbortError",
    "AgentSdkError",
    "CodexRefreshError",
    "Error",
    "ModelError",
    "RangeError",
    "TypeError",
];
const SAFE_CODES: &[&str] = &[
    "ABORTED",
    "CODEX_AUTH_FAILED",
    "CODEX_AUTH_MALFORMED",
    "CODEX_REAUTH_REQUIRED",
    "CODEX_REFRESH_TRANSIENT",
    "INVALID_CREDENTIAL",
    "MISSING_CREDENTIAL",
    "TIMEOUT",
];

pub(super) fn record(input: &Value) -> Value {
    let provider = string(input.get(1));
    let operation = string(input.get(2));
    if operation == "discover" {
        json!({
            "name": "sdk.integration.request",
            "failureMessage": "model catalog operation failed",
            "data": { "integration": "model-catalog", "provider": provider, "operation": operation,
                "origin": input.get(3) },
        })
    } else {
        json!({
            "name": "sdk.credential.operation",
            "failureMessage": "credential operation failed",
            "data": { "provider": provider, "operation": operation },
        })
    }
}

pub(super) fn error(input: &Value) -> Value {
    let safe = input.get(0).unwrap_or(&Value::Null);
    let kind = string(safe.get("type"));
    let kind = if SAFE_TYPES.contains(&kind) { kind } else { "Error" };
    let mut result = json!({ "type": kind, "message": input.get(1) });
    if let Some(code) = safe.get("code").filter(|code| SAFE_CODES.contains(&string(Some(code)))) {
        crate::provider_http::put(&mut result, "code", code.clone());
    }
    for field in ["status", "retryable"] {
        if let Some(value) = safe.get(field) {
            crate::provider_http::put(&mut result, field, value.clone());
        }
    }
    result
}
