//! Portable policy used by Core's leaf APIs.

pub(crate) mod api_key;
pub mod assembly;
mod attribution;
pub use attribution::AppIdentity;
/// SDK identity for requests sent by the native host.
pub fn user_agent() -> String {
    AppIdentity::default().user_agent()
}
mod call_config;
pub mod capability_constants;
pub mod capability_data;
pub mod constants;
pub mod deep_freeze;
mod embedding;
mod embedding_profile;
pub use embedding_profile::estimate_embedding_tokens;
pub use error_codes::CONTEXT_WINDOW_EXCEEDED as CONTEXT_WINDOW_EXCEEDED_CODE;
pub use errors::is_context_window_exceeded_error;
pub mod error_codes;
pub(crate) mod errors;
pub mod identifier;
pub(crate) mod integration;
pub(crate) mod message;
pub mod observation_queue;
mod platform;
mod primitives;
pub(crate) mod retry;
pub mod settlement;
pub mod stream;
mod timing;
mod tool_schema;

use crate::io::bridge::policy::{self, Effect, Fault};
use serde_json::{Value, json};

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "contextOverflow" | "quotaExceeded" | "modelError" | "modelFailure" | "diagnosticCode" | "errorChain"
        | "identityConflict" => errors::dispatch(operation, input, host),
        "hasImage"
        | "hasDocument"
        | "imagePlaceholder"
        | "documentPlaceholder"
        | "projectImages"
        | "projectDocuments"
        | "createMessage"
        | "createUserMessage"
        | "createAssistantMessage"
        | "createTextMessage"
        | "createToolResultMessage" => message::dispatch(operation, input, host),
        "integrationStart" | "integrationAttempt" | "integrationFinish" | "integrationCode" | "integrationScope" => {
            integration::dispatch(operation, input, host)
        }
        "compositionText" | "compositionLength" => capability_data::check(operation, input),
        "utf8Bytes" => Ok(json!(
            crate::js_json_utf16::text_size(input.as_str().unwrap_or_default()).1
        )),
        "capabilityStart" | "capabilityEnd" | "capabilityErrorStatus" => platform::dispatch(operation, input, host),
        crate::embedding::errors::VALIDATION_OPERATION => embedding::dispatch(operation, input, host),
        "embeddingUnlisted"
        | "embeddingProfile"
        | "embeddingLimits"
        | "embeddingUnknownCapabilities"
        | "embeddingSpace"
        | "embeddingSpaces"
        | "embeddingUsage"
        | "embeddingUsageStatus"
        | "embeddingEstimateText"
        | "embeddingEstimateBytes" => embedding_profile::dispatch(operation, input, host),
        "retryPrefix"
        | "retryBuffer"
        | "retrySignal"
        | "retryEmpty"
        | "retryTeardown"
        | "retryTimeout"
        | "retryBackoff"
        | "retryRequestedDelay"
        | "retryAllowed" => retry::dispatch(operation, input, host),
        "idleTimer" | "idleEnabled" | "idleTeardown" | "drainBackoff" | "drainRequest" | "drainStart" | "drainDone"
        | "drainWake" | "drainEarliest" | "drainTentative" | "drainDown" => timing::dispatch(operation, input, host),
        "capabilityInvoke" => host("invoke", Value::Null),
        "userAgent" | "attributionHeaders" => Ok(attribution::format(operation, input)),
        "assertNeverMessage" => Ok(primitives::unreachable_variant(input)),
        "normalizeApiKey" => Ok(api_key::normalize(input)),
        "isNativeToolSchema" => tool_schema::is_native(host),
        "callConfigEquals" => call_config::equal(host),
        "randomHex" => input
            .as_u64()
            .filter(|n| (1..=u64::from(constants::PLATFORM_MAX_RANDOM_BYTES)).contains(n))
            .map(Value::from)
            .ok_or_else(|| Fault::new("RangeError", "Random identifier size exceeds its bound")),
        "timeout" => timeout(input),
        _ => Err(Fault::new("TypeError", "Unknown Core leaf operation")),
    }
}

pub(crate) const TIMEOUT_ERROR: &str = "Timeout must be a bounded integer number of milliseconds";

pub(crate) fn valid_timeout(ms: f64, allow_zero: bool) -> bool {
    let minimum = if allow_zero { 0.0 } else { 1.0 };
    ms.fract() == 0.0 && (minimum..=f64::from(constants::MAX_TIMER_MS)).contains(&ms)
}

pub(crate) fn timeout(input: &Value) -> Result<Value, Fault> {
    let zero = input.get("allowZero") == Some(&Value::Bool(true));
    input
        .get("value")
        .filter(|value| value.as_f64().is_some_and(|ms| valid_timeout(ms, zero)))
        .cloned()
        .ok_or_else(|| Fault::new("RangeError", TIMEOUT_ERROR))
}

pub fn binding(
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, String) -> Result<String, String>,
) -> serde_json::Result<String> {
    policy::binding(input, |value, host| dispatch(operation, value, host), effect)
}
