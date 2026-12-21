use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Value, json};

pub(super) const EMBEDDING_CHECKS: [&str; 16] = [
    "mappingIndexFaithful",
    "mappingInvalidRejected",
    "vectorValidation",
    "batchLimitsRespected",
    "batchMemoryBounded",
    "abortStopsUnsent",
    "closeCoversOperation",
    "retryNoResend",
    "timeoutDispatchUnknown",
    "cacheKeyComposition",
    "spaceGuard",
    "noModelFallback",
    "pluginGenerationOnly",
    "pluginEmbeddingOnly",
    "usageHonesty",
    "tracePrivacy",
];

const EMBEDDING_SCENARIOS: [&str; 12] = [
    "embedding-success",
    "embedding-reordered-response",
    "embedding-invalid-index",
    "embedding-invalid-vector",
    "embedding-batch-limits",
    "embedding-abort-in-flight",
    "embedding-retry-cost",
    "embedding-missing-usage",
    "embedding-cache-key",
    "embedding-space-mismatch",
    "embedding-only-runtime",
    "generation-only-plugin",
];

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "testkit.embeddingInputs" => embedding_inputs(input)?,
        "testkit.embeddingScenarios" => json!(EMBEDDING_SCENARIOS),
        "testkit.embeddingCheckIds" => json!(EMBEDDING_CHECKS.map(super::embedding_checks::check_id)),
        "testkit.embeddingChecks" => json!(EMBEDDING_CHECKS),
        "testkit.copilotExchange" => return exchange(input, host),
        "testkit.sameVector" => json!(same_vector(input)),
        "testkit.accountedInputs" => {
            let cache = input.get(0).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let provider = input.get(1).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let count = input.get(2).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let total = cache + provider;
            let detail = "cache and provider counts must sum to the call";
            super::assert(
                total == count,
                &format!("usage accounts for {total} inputs in a call of {count}; {detail}"),
            )?;
            Value::Null
        }
        _ => return Err(Fault::invalid("unknown testkit policy operation")),
    })
}

pub(crate) fn embedding_inputs(input: &Value) -> Result<Value, Fault> {
    let count = input
        .get("count")
        .and_then(Value::as_f64)
        .unwrap_or_default()
        .max(0.0)
        .floor();
    if count > f64::from(u32::MAX) || input.get("overflow") == Some(&Value::Bool(true)) {
        return Err(Fault::new("RangeError", "Invalid array length"));
    }
    let count = format!("{count:.0}").parse().unwrap_or(0_u32);
    let label = string(input.get("label"));
    let sentinel = "EMBEDDING_CONFORMANCE_CONTENT/PRIVATE~SENTINEL%";
    Ok(Value::Array(
        (0..count)
            .map(|index| {
                json!(format!(
                    "{sentinel} {label} document {index} body-{index}-payload payload {index}"
                ))
            })
            .collect(),
    ))
}

fn exchange(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let url = if let Some(url) = input.as_str() {
        url
    } else {
        string(input.get("url"))
    };
    if !url.contains(super::copilot_conformance::COPILOT_TOKEN_EXCHANGE_PATH) {
        return Ok(Value::Null);
    }
    let now = host("clock", Value::Null)?;
    let expires_at = (now.as_f64().unwrap_or(f64::NAN) / 1_000.0).floor() + 1_800.0;
    Ok(json!({ "status": 200, "headers": { "content-type": "application/json" }, "expiresAt": expires_at }))
}

fn same_vector(input: &Value) -> bool {
    let left = input.get(0).and_then(Value::as_array);
    let right = input.get(1).and_then(Value::as_array);
    left.zip(right).is_some_and(|(left, right)| {
        left.len() == right.len()
            && left.iter().zip(right).all(|(left, right)| {
                left.as_f64()
                    .zip(right.as_f64())
                    .is_some_and(|(left, right)| left == right)
            })
    })
}
