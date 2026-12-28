use std::fmt::Write;

use crate::{http::SseEvent, io::Host};
use serde_json::{Map, Value, json};

use super::policy::sensitive_header_name;
use super::session::{Endpoint, Session, WireBody};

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

pub(super) struct ResponseLog {
    headers: Map<String, Value>,
    pub(super) frames: Vec<SseEvent>,
}

impl ResponseLog {
    pub(super) fn new(headers: &[(String, String)]) -> Self {
        Self {
            headers: redact(headers, &[]),
            frames: Vec::new(),
        }
    }

    pub(super) fn record(self, session: &Session<'_, impl Host>) -> Value {
        let mut record = json!({
            "schemaVersion": 1,
            "type": "provider-response",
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
