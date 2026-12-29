pub mod companion_key;
pub mod constants;
pub(crate) mod error;
mod error_host;
mod event;
pub use event::{
    CallIds, CallKind, CallSpan, CallSpans, Correlation, EmbeddingSummary, ObservationEvent, ObservationPhase,
    RunStatus, RuntimeSpan,
};
pub(crate) mod local;
mod privacy;
mod span;
mod usage;
pub(crate) mod validation;

use crate::io::bridge::sync_policy::{self, Fault, Host};
use crate::observation_keys::{SECRET, normalize_observation_key, observation_key_flags};
use serde_json::{Value, json};

pub use validation::valid_id;

pub fn binding(
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, String) -> Result<String, String>,
) -> serde_json::Result<String> {
    sync_policy::binding(input, effect, |input, host| dispatch(operation, input, host))
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "privacyPacket" => Ok(local::packet(input).unwrap_or_default()),
        "sanitizeData" | "sanitizeEvent" | "sanitizeDeliveryEvent" => privacy::sanitize(operation, input, host),
        "usageCoverage" | "billedWithoutUsage" => usage::dispatch(operation, input, host),
        "clockOrigin" | "wallTimestamp" | "randomId" => host(operation, input.clone()),
        "monotonicElapsed" => {
            let now = host("clockOrigin", Value::Null)?.as_f64().unwrap_or_default();
            Ok(json!((now - input.as_f64().unwrap_or_default()).max(0.0)))
        }
        "traceDuration" => Ok(json!(
            input
                .get(0)
                .and_then(Value::as_f64)
                .zip(input.get(1).and_then(Value::as_f64))
                .map(|(start, end)| (end - start).max(0.0))
        )),
        "traceparentMatches" => Ok(json!(validation::traceparent_matches(input))),
        "secretKey" => Ok(json!(
            observation_key_flags(&normalize_observation_key(string(Some(input)))) & SECRET != 0
        )),
        "spanIdentity" => Ok(json!(span::identity(input))),
        "spanPacket" => Ok(span::packet(input).unwrap_or_default()),
        "safeErrorFromHost" => error_host::record(input, host),
        "disabledDelivery" => Ok(disabled_delivery()),
        "safeError" => Ok(error::record(input)),
        "receipt" => validation::receipt(input),
        "traceId" => Ok(json!(valid_id(input, 32))),
        "spanId" => Ok(json!(valid_id(input, 16))),
        "traceparent" => Ok(traceparent(string(input.get(0)), string(input.get(1))).into()),
        "sequence" => input
            .as_u64()
            .filter(|value| (1..=MAX_SAFE_INTEGER).contains(value))
            .map(|_| input.clone())
            .ok_or_else(|| Fault::new("RangeError", "observation sequence exhausted")),
        "serializedBytes" => Ok(json!(
            input.as_str().map_or(0, |text| crate::js_json_utf16::text_size(text).1)
        )),
        _ => crate::observability::dispatch(operation, input, host),
    }
}

pub(crate) const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

pub(crate) fn string(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn traceparent(trace: &str, span: &str) -> String {
    format!("00-{trace}-{span}-01")
}

pub(crate) fn disabled_delivery() -> Value {
    json!({
        "mode": "operational", "requiredBoundary": "none", "reachedBoundary": "none",
        "complete": true, "acceptedCritical": 0, "rejectedCritical": 0, "pendingCritical": 0,
    })
}
