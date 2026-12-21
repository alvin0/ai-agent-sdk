use super::{estimate::estimate, usage};
use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{callback_error, policy_fault},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    timeout_ms: u64,
}

pub async fn run(host: &impl Host, config: Config, signal: &AbortSignal) -> Result<Value, Value> {
    let response = estimate(host, Value::Null, config.timeout_ms, signal).await;
    let cleanup = AbortSignal::default();
    let closed = host
        .call("ledger.usageClosed", Value::Null, &cleanup)
        .await
        .map_err(callback_error)?;
    if closed.as_bool() == Some(true) {
        return Ok(json!({ "closed": true }));
    }
    response.map_err(|error| match error {
        HostError::Timeout => policy_fault("Error", "usage estimation deadline exceeded"),
        error => callback_error(error),
    })?;
    let estimates = host
        .call("ledger.estimateCounters", Value::Null, &cleanup)
        .await
        .map_err(callback_error)?;
    let validation = usage::read_counters(&estimates).validate(false);
    if validation.invalid_fields != 0
        || validation.invalid_relationships != 0
        || validation.overflow
        || validation.counters.values().into_iter().all(|value| value.is_none())
    {
        return Err(policy_fault(
            "TypeError",
            "usage estimator returned invalid or empty counters",
        ));
    }
    let reported = host
        .call("ledger.reportedCounters", Value::Null, &cleanup)
        .await
        .map_err(callback_error)?;
    let estimated = usage::without_reported(validation.counters, &reported);
    if estimated.is_empty() {
        return Err(policy_fault(
            "TypeError",
            "usage estimator did not cover a missing counter",
        ));
    }
    let coverage = if reported.as_object().is_some_and(|reported| !reported.is_empty()) {
        "partial"
    } else {
        "estimated"
    };
    Ok(json!({ "closed": false, "estimated": estimated, "coverage": coverage }))
}
