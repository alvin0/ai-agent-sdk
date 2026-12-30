use crate::execution::retry::ProviderRetryDelay;
use crate::{
    io::{
        AbortSignal, Host,
        bridge::{
            callback_error,
            policy::{Effect, Fault},
        },
    },
    leaf,
};
use serde_json::{Value, json};
use std::time::Duration;

pub(crate) fn turn_cap(limit: f64) -> f64 {
    limit * 3.0
}

pub(crate) fn used(failures: f64) -> f64 {
    if failures.is_nan() {
        failures
    } else {
        (failures - 1.0).max(0.0)
    }
}

pub(crate) fn exhausted(retries: f64, limit: f64) -> bool {
    retries >= limit
}

pub(crate) fn terminal(code: &str) -> bool {
    matches!(code, "STEP_REJECTED" | "CHECKPOINT_FAILED" | "INVALID_TOOL_CALL")
}

pub(crate) fn wait_ms(backoff: f64, suggestion: ProviderRetryDelay) -> ProviderRetryDelay {
    match suggestion {
        ProviderRetryDelay::GiveUp => ProviderRetryDelay::GiveUp,
        ProviderRetryDelay::Requested(requested) if requested > backoff => suggestion,
        _ => ProviderRetryDelay::Local,
    }
}

pub(crate) fn past_deadline(now: f64, delay: f64, deadline: f64) -> bool {
    now + delay >= deadline
}

pub fn cap(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if !input.is_null() {
        let limit = number(input);
        if limit == f64::INFINITY || (limit.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&limit)) {
            return Ok(input.clone());
        }
        return Err(Fault::new(
            "Error",
            "requestRetryHook.maxRetriesPerTurn must be a non-negative safe integer",
        ));
    }
    if host("mode", Value::Null)? != "normal" {
        return Ok(json!("Infinity"));
    }
    let default = turn_cap(number(&host("maxRetries", Value::Null)?));
    if default.is_finite() {
        cap(&json!(default), host)
    } else {
        cap(&json!("NaN"), host)
    }
}

fn number(value: &Value) -> f64 {
    match value.as_str() {
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        Some("-0") => -0.0,
        _ => value.as_f64().unwrap_or(f64::NAN),
    }
}

fn admission(input: &Value, host: &mut Effect<'_>) -> Result<Option<f64>, Fault> {
    if host("aborted", Value::Null)? == true {
        return Ok(None);
    }
    let failures = number(&host("failures", Value::Null)?);
    let used = used(failures);
    if exhausted(number(&host("retries", Value::Null)?), number(input)) {
        return Ok(None);
    }
    let code = host("code", Value::Null)?;
    if code.as_str().is_some_and(terminal) {
        return Ok(None);
    }
    let allowed = leaf::dispatch("retryAllowed", &Value::Null, &mut |kind, arg| match kind {
        "attempt" => Ok(json!(used)),
        "matchesCode" => host(kind, code.clone()),
        _ => host(kind, arg),
    })?;
    Ok((allowed == true).then_some(used + 1.0))
}

pub fn delay(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let Some(attempt) = admission(input, host)? else {
        return Ok(Value::Null);
    };
    let requested = host("requested", Value::Null)?;
    let backoff = leaf::dispatch("retryBackoff", &json!(attempt), host)?;
    let requested = leaf::dispatch("retryRequestedDelay", &requested, host)?;
    let suggestion = match &requested {
        Value::Null => ProviderRetryDelay::Local,
        Value::String(value) if value == "give-up" => ProviderRetryDelay::GiveUp,
        other => ProviderRetryDelay::Requested(number(other)),
    };
    let delay = match wait_ms(number(&backoff), suggestion) {
        ProviderRetryDelay::GiveUp => return Ok(Value::Null),
        ProviderRetryDelay::Requested(_) => requested,
        ProviderRetryDelay::Local => backoff,
    };
    let deadline = host("deadline", Value::Null)?;
    if !deadline.is_null() && past_deadline(number(&host("now", Value::Null)?), number(&delay), number(&deadline)) {
        return Ok(Value::Null);
    }
    Ok(delay)
}

pub async fn wait(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let delay = input.get("delay").cloned().unwrap_or_default();
    if input.get("custom") == Some(&Value::Bool(true)) {
        host.call("wait", delay, signal).await.map_err(callback_error)?;
    } else {
        let milliseconds = number(&delay).min(2_147_483_647.0);
        let duration = Duration::try_from_secs_f64(milliseconds / 1000.0).unwrap_or_default();
        if let Err(error) = host
            .sleep(u64::try_from(duration.as_millis()).unwrap_or_default(), signal)
            .await
        {
            if signal.is_aborted() {
                return Ok(json!("fail"));
            }
            return Err(callback_error(error));
        }
    }
    let aborted = signal.is_aborted()
        || host
            .call("aborted", Value::Null, signal)
            .await
            .map_err(callback_error)?
            == true;
    Ok(json!(if aborted { "fail" } else { "retry" }))
}
