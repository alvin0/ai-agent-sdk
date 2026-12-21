//! Generate a local span when the host's span callback fails.
use super::{Correlation, SpanFields, SpanHandle};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(super) fn correlation(
    (run_id, trace_id): (&str, &str),
    parent: Option<&Correlation>,
    handle: SpanHandle,
    fields: &SpanFields,
) -> Correlation {
    use std::fmt::Write as _;

    let digest = Sha256::new()
        .chain_update(b"agent-sdk fallback observation span\0")
        .chain_update(run_id.as_bytes())
        .chain_update(handle.0.to_be_bytes())
        .finalize();
    let mut span_id = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        let _ = write!(span_id, "{byte:02x}");
    }
    let field = |key: &str| fields.get(key).and_then(Value::as_str).map(str::to_owned);
    Correlation {
        trace_id: parent.map_or_else(|| trace_id.to_owned(), |parent| parent.trace_id.clone()),
        span_id,
        parent_span_id: parent.map(|parent| parent.span_id.clone()),
        run_id: run_id.to_owned(),
        conversation_id: field("conversationId").or_else(|| parent.and_then(|parent| parent.conversation_id.clone())),
        session_id: field("sessionId").or_else(|| parent.and_then(|parent| parent.session_id.clone())),
        turn_id: field("turnId"),
        tool_call_id: field("toolCallId"),
        model_call_id: None,
        attempt_id: None,
        provider_request_id: None,
    }
}
