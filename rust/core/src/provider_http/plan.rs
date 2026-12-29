use super::{Request, decode::Codec};
use crate::http::SseLimits;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Facts {
    display_name: String,
    provider: String,
    model: String,
    headers: Vec<(String, String)>,
    #[serde(default)]
    sensitive_header_names: Vec<String>,
    log_request: bool,
    admission: bool,
    error_code: bool,
    pipeline: Pipeline,
    transport_limits: TransportLimits,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Pipeline {
    json: bool,
    raw: bool,
    log_response: bool,
    codec: Option<Codec>,
    limits: SseLimits,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransportLimits {
    request_timeout_ms: Option<u64>,
    request_logger_timeout_ms: Value,
    max_request_bytes: usize,
    max_error_body_bytes: usize,
    max_response_bytes: usize,
    max_response_chunks: usize,
}

impl From<Facts> for Request {
    fn from(facts: Facts) -> Self {
        let pipeline = facts.pipeline;
        let bounds = facts.transport_limits;
        let request_logger_timeout_ms = bounds
            .request_logger_timeout_ms
            .as_u64()
            .and_then(|ms| u32::try_from(ms).ok())
            .map(u64::from);
        Self {
            display_name: facts.display_name,
            provider: facts.provider,
            model: facts.model,
            headers: facts.headers,
            sensitive_header_names: facts.sensitive_header_names,
            log_request: facts.log_request,
            host_request_log_body: facts.log_request,
            admission: facts.admission,
            error_code: facts.error_code,
            log_response: pipeline.log_response,
            raw: pipeline.raw,
            json: pipeline.json,
            batch_emits: pipeline.codec.is_some(),
            codec: pipeline.codec,
            request_timeout_ms: bounds.request_timeout_ms,
            request_logger_timeout_ms,
            max_request_bytes: bounds.max_request_bytes,
            max_error_body_bytes: bounds.max_error_body_bytes,
            limits: SseLimits {
                max_response_bytes: bounds.max_response_bytes,
                max_response_chunks: bounds.max_response_chunks,
                ..pipeline.limits
            },
        }
    }
}

/// Typed binding input. No generic request tree is needed to decode an adapter plan.
#[cfg(feature = "js-glue")]
pub(super) fn generation(text: &str) -> serde_json::Result<Request> {
    crate::js_json_utf16::from_host::<Facts>(text).map(Request::from)
}

/// Materialize the pipeline from bounded connection facts and host capabilities.
pub(super) fn decode(mut input: Value) -> serde_json::Result<Request> {
    match input.as_object_mut().and_then(|fields| fields.remove("bridgeRequest")) {
        Some(facts) => serde_json::from_value::<Facts>(facts).map(Request::from),
        None => serde_json::from_value(input),
    }
}

// Compact capture of the validated, prepared transport. The two boolean
// capabilities are independent: an observer does not imply an error mapper.
#[cfg(feature = "js-glue")]
pub(super) fn prepared(packet: &super::copilot::Admission) -> serde_json::Result<Request> {
    #[derive(Deserialize)]
    struct Capture(
        String,
        String,
        String,
        Vec<(String, String)>,
        Option<Vec<String>>,
        Pipeline,
        String,
        String,
    );
    let Capture(display_name, provider, model, headers, sensitive, mut pipeline, admission, error_code) =
        crate::js_json_utf16::from_host(&packet.text)?;
    let sse: SseLimits = serde_json::from_value(packet.sse.clone())?;
    pipeline.limits.max_events = sse.max_events;
    pipeline.limits.max_event_chars = sse.max_event_chars;
    Ok(Facts {
        display_name,
        provider,
        model,
        headers,
        sensitive_header_names: sensitive.unwrap_or_default(),
        pipeline,
        transport_limits: serde_json::from_value(packet.transport.clone())?,
        log_request: false,
        admission: admission != "undefined",
        error_code: error_code != "undefined",
    }
    .into())
}
