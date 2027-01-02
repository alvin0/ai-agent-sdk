use crate::{
    composition::retry::schedule,
    execution::retry::{ProviderRetryDelay, RetryAdmission, RetryFacts, js_min, provider_delay_with, retry_power},
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "retryPrefix" => {
            let (chunk, held, cap): (crate::retry_stream::PrefixChunk, f64, f64) =
                serde_json::from_value(input.clone()).map_err(|_| Fault::new("TypeError", "invalid retry prefix"))?;
            Ok(json!(chunk.hold(held, cap)))
        }
        "retryBuffer" if input == true => Ok(json!(crate::retry_stream::DEFAULT_PREFIX)),
        "retryBuffer" if input.is_null() => Err(Fault::new(
            "RangeError",
            "bufferReasoningPrefix.maxChunks must be a positive safe integer",
        )),
        "retryBuffer" => Ok(input.clone()),
        "retrySignal" if input == true => Ok(Value::Null),
        "retrySignal" => Ok(json!({
            "code":"INVALID_REQUEST", "message":"an always retry policy requires an AbortSignal or deadline"
        })),
        "retryEmpty" => {
            Ok(json!({"code":crate::retry_stream::EMPTY_CODE,"message":crate::retry_stream::EMPTY_MESSAGE}))
        }
        "retryTeardown" => Ok(json!(schedule::DEFAULT_TEARDOWN_MS)),
        "retryTimeout" => Ok(json!({
            "code": schedule::TIMEOUT_CODE, "message": schedule::timeout_message(read_number(input))
        })),
        "retryBackoff" => backoff(read_number(input), host).map(number_fact),
        "retryRequestedDelay" => requested_delay(read_number(input), host),
        "retryAllowed" => {
            let always = host("mode", Value::Null)? == "always";
            let allowed = always || host("matchesCode", input.clone())? == Value::Bool(true);
            let (retries, max_retries) = if allowed && !always {
                (get_number(host, "attempt")?, get_number(host, "maxRetries")?)
            } else {
                (0.0, 0.0)
            };
            Ok(json!(
                RetryFacts {
                    aborted: false,
                    always,
                    allowed_code: allowed,
                    retries,
                    max_retries
                }
                .admission()
                    == RetryAdmission::Retry
            ))
        }
        _ => Err(Fault::new("TypeError", "Unknown Core retry operation")),
    }
}

fn requested_delay(requested: f64, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let effects = std::cell::RefCell::new(host);
    let suggested = provider_delay_with(
        requested,
        || get_number(*effects.borrow_mut(), "maxDelay"),
        || Ok(effects.borrow_mut()("mode", Value::Null)? == "always"),
    )?;
    Ok(match suggested {
        ProviderRetryDelay::Requested(value) => number_fact(value),
        ProviderRetryDelay::GiveUp => json!("give-up"),
        ProviderRetryDelay::Local => Value::Null,
    })
}

fn backoff(attempt: f64, host: &mut Effect<'_>) -> Result<f64, Fault> {
    let exponent = (attempt - 1.0).clamp(0.0, 1024.0);
    let initial = get_number(host, "initialDelay")?;
    let power = match retry_power(attempt) {
        Ok(power) => power,
        Err(_) => read_number(&host("exponent", json!(exponent))?),
    };
    let exponential = js_min(initial * power, get_number(host, "maxDelay")?);
    let base = 1.0 - get_number(host, "jitter")?;
    let spread = 2.0 * get_number(host, "jitter")?;
    let jitter = base + spread * get_number(host, "random")?;
    Ok(js_min(exponential * jitter, get_number(host, "maxDelay")?))
}

fn get_number(host: &mut Effect<'_>, name: &str) -> Result<f64, Fault> {
    host(name, Value::Null).map(|value| read_number(&value))
}

pub(crate) fn read_number(value: &Value) -> f64 {
    match value.as_str() {
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        Some("-0") => -0.0,
        _ => value.as_f64().unwrap_or(f64::NAN),
    }
}

pub(crate) fn number_fact(value: f64) -> Value {
    if value.is_nan() {
        return json!("NaN");
    }
    if value.is_infinite() {
        return json!(if value.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        });
    }
    if value == 0.0 && value.is_sign_negative() {
        return json!("-0");
    }
    json!(value)
}
