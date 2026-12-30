use serde_json::{Value, json};

pub(super) fn normalize(input: &Value) -> Value {
    match check(input.as_str().unwrap_or_default()) {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(reason) => json!({ "ok": false, "reason": reason }),
    }
}

/// Reason for rejecting an API key, excluding the key itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ApiKeyRejection {
    /// Missing or blank after trimming.
    Empty,
    /// A character outside printable non-space ASCII.
    IllegalCharacters,
}

/// Trim a raw key and validate its use in a header. Returns a slice of the original input.
pub fn check(raw: &str) -> Result<&str, ApiKeyRejection> {
    let value = crate::provider_http::policy::js_trim(raw);
    if value.is_empty() {
        Err(ApiKeyRejection::Empty)
    } else if value.bytes().all(|byte| (b'!'..=b'~').contains(&byte)) {
        Ok(value)
    } else {
        Err(ApiKeyRejection::IllegalCharacters)
    }
}

pub(crate) fn refusal(reason: &str, provider: &str, reference: &str) -> String {
    if reason == "empty" {
        format!("{provider}: the API key resolved from {reference} is blank; set {reference} to the raw key")
    } else {
        format!(
            "{provider}: the API key resolved from {reference} contains characters no HTTP header can carry; \
             set {reference} to the raw key alone"
        )
    }
}
