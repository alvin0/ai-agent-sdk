use std::fmt::Write;

use crate::{http::SseEvent, io::Host};
use serde_json::{Map, Value, json};

use super::policy::sensitive_header_name;
use super::session::{Endpoint, Session, WireBody};

/// HTTP fields required by transport and error handling when no wire log is requested.
pub const TRANSPORT_HEADERS: [&str; 7] = [
    "content-type",
    "content-length",
    "retry-after",
    "request-id",
    "x-request-id",
    "x-requestid",
    "cf-ray",
];

/// Capture all response fields only for an observable SSE response. The
/// transport otherwise needs just the selected fields, even on HTTP errors.
pub fn log_response_headers(ok: bool, body: bool, content_type: Option<&str>) -> bool {
    ok && body && content_type.is_some_and(crate::http::is_event_stream)
}

pub(super) fn request_id(host: &impl Host) -> String {
    let mut bytes = [0u8; 16];
    if host.random_bytes(&mut bytes).is_err() {
        return format!("request-{}", host.now_ms());
    }
    let mut id = String::with_capacity(36);
    for (index, byte) in bytes.into_iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        let byte = match index {
            6 => 0x40 | (byte & 0x0f),
            8 => 0x80 | (byte & 0x3f),
            _ => byte,
        };
        let _ = write!(id, "{byte:02x}");
    }
    id
}

pub(super) fn request(session: &Session<'_, impl Host>, endpoint: &Endpoint, body: &WireBody, bytes: usize) -> Value {
    let body_value = if session.request.host_request_log_body {
        None
    } else {
        body.encoded
            .as_ref()
            .and_then(|encoded| crate::js_json_utf16::from_host::<Value>(encoded).ok())
    };
    json!({
        "schemaVersion": 1,
        "type": "provider-request",
        "id": session.log_id,
        "timestampMs": session.host.now_ms(),
        "provider": session.request.provider,
        "model": session.request.model,
        "method": "POST",
        "url": endpoint.log_url.as_ref().unwrap_or(&endpoint.url),
        "headers": redact(&session.request.headers, &session.request.sensitive_header_names),
        "body": body_value,
        "bodyBytes": bytes,
    })
}

/// A redacted HTTP response and the SSE frames seen by the decoder.
/// Frame data may contain the full model answer. Logging is off by default.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResponseLogRecord {
    /// Identifier shared with the underlying physical request.
    pub id: String,
    /// Time the response log was produced, in milliseconds since the Unix epoch.
    pub timestamp_ms: f64,
    /// Provider route used for this attempt.
    pub provider: String,
    /// Model id used for this attempt.
    pub model: String,
    /// HTTP response status.
    pub status: u16,
    /// Complete response header set, with sensitive values replaced.
    pub headers: std::collections::BTreeMap<String, String>,
    /// Provider-assigned id if one was returned.
    pub provider_request_id: Option<String>,
    /// Every event decoded so far, in arrival order.
    pub frames: Vec<SseEvent>,
}

impl ProviderResponseLogRecord {
    /// Version of the provider response log format.
    pub const SCHEMA_VERSION: u8 = 1;

    /// Record type used by the TypeScript binding.
    pub const TYPE: &str = "provider-response";
}

pub(super) struct ResponseLog {
    headers: Map<String, Value>,
    pub(super) frames: Vec<SseEvent>,
}

impl ResponseLog {
    pub(super) fn new(headers: &[(String, String)]) -> Self {
        Self {
            headers: response_headers(headers),
            frames: Vec::new(),
        }
    }

    pub(super) fn record(self, session: &Session<'_, impl Host>) -> Value {
        let mut record = json!({
            "schemaVersion": ProviderResponseLogRecord::SCHEMA_VERSION,
            "type": ProviderResponseLogRecord::TYPE,
            "id": session.log_id,
            "timestampMs": session.host.now_ms(),
            "provider": session.request.provider,
            "model": session.request.model,
            "status": session.evidence.http_status,
            "headers": self.headers,
            "frames": self.frames,
        });
        if let Some(id) = &session.evidence.provider_request_id {
            crate::provider_http::put(&mut record, "providerRequestId", json!(id));
        }
        record
    }
}

fn redact(headers: &[(String, String)], sensitive: &[String]) -> Map<String, Value> {
    headers
        .iter()
        .map(|(name, value)| {
            let value = if sensitive.iter().any(|entry| entry.eq_ignore_ascii_case(name)) || sensitive_header_name(name)
            {
                "[REDACTED]"
            } else {
                value
            };
            (name.clone(), json!(value))
        })
        .collect()
}

// Fetch combines repeated fields. The native client supplies one pair per line.
fn response_headers(headers: &[(String, String)]) -> Map<String, Value> {
    let mut combined = std::collections::BTreeMap::<String, String>::new();
    for (name, value) in headers {
        combined
            .entry(name.to_ascii_lowercase())
            .and_modify(|first| {
                first.push_str(", ");
                first.push_str(value);
            })
            .or_insert_with(|| value.clone());
    }
    redact(&combined.into_iter().collect::<Vec<_>>(), &[])
}
