pub mod remote;
use crate::io::{
    AbortSignal, Host, HostError,
    bridge::sync_policy::{Fault, Host as SyncHost},
};
use crate::observation::{MAX_SAFE_INTEGER, string};
use serde_json::{Map, Value, json};

pub(super) fn policy(operation: &str, input: &Value, host: &mut SyncHost<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "fetch.id" => {
            let id = string(Some(input));
            if !super::storage::safe_id(id) {
                return Err(Fault::invalid(
                    "Fetch observation exporter id must be a safe 1-64 character identifier",
                ));
            }
            input.clone()
        }
        "fetch.options" => options(host)?,
        "fetch.response" => response(input),
        "fetch.limit" => json!(
            number(input, "bytes") > number(input, "maxAckBytes")
                || number(input, "chunks") > number(input, "maxAckChunks")
        ),
        "fetch.admit" => json!(number(input, "count") <= number(input, "maxBatchEvents")),
        _ => return Err(Fault::invalid("unknown fetch observation policy operation")),
    })
}

fn options(host: &mut SyncHost<'_>) -> Result<Value, Fault> {
    let endpoint = host("endpoint", Value::Null)?;
    if endpoint.get("hasCredentials") == Some(&Value::Bool(true)) {
        return Err(Fault::invalid("observation endpoint must not contain credentials"));
    }
    let protocol = string(endpoint.get("protocol"));
    let local = matches!(
        string(endpoint.get("hostname")),
        "localhost" | "127.0.0.1" | "[::1]" | "::1"
    );
    if !(protocol == "https:"
        || (protocol == "http:" && local && endpoint.get("allowInsecureHttp") == Some(&Value::Bool(true))))
    {
        return Err(Fault::invalid("observation endpoint must use https"));
    }
    let headers = host("headers", Value::Null)?;
    let mut result = Map::new();
    result.insert("headers".into(), normalize_headers(&headers)?);
    for (key, default, integer) in [
        ("requestTimeoutMs", 10_000, true),
        ("maxAttempts", 8, true),
        ("baseDelayMs", 250, false),
        ("maxDelayMs", 30_000, false),
        ("maxBatchEvents", 256, true),
        ("maxBatchBytes", 512 * 1024, true),
        ("maxAckBytes", 64 * 1024, true),
        ("maxAckChunks", 1_000, true),
    ] {
        let value = host("option", json!({"key": key, "default": default}))?;
        let valid = value.as_f64().is_some_and(|number| {
            number.is_finite()
                && if integer {
                    (1.0..=9_007_199_254_740_991.0).contains(&number) && number.fract() == 0.0
                } else {
                    number >= 0.0
                }
        });
        if !valid {
            let kind = if integer {
                "a positive safe integer"
            } else {
                "a non-negative finite number"
            };
            return Err(Fault::new("RangeError", format!("{key} must be {kind}")));
        }
        result.insert(key.into(), value);
    }
    Ok(Value::Object(result))
}

fn normalize_headers(headers: &Value) -> Result<Value, Fault> {
    let mut result = Map::new();
    if let Some(headers) = headers.as_object() {
        for (name, value) in headers {
            let normalized = name.to_ascii_lowercase();
            if matches!(
                normalized.as_str(),
                "content-length" | "content-type" | "host" | "idempotency-key"
            ) {
                return Err(Fault::invalid(format!(
                    "observation header {name} is managed by the exporter"
                )));
            }
            let valid_name = !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&byte));
            if !valid_name || !value.as_str().is_some_and(|value| !value.contains(['\r', '\n'])) {
                return Err(Fault::invalid(format!("observation header {name} is invalid")));
            }
            result.insert(normalized, value.clone());
        }
    }
    Ok(Value::Object(result))
}

fn response(input: &Value) -> Value {
    let status = number(input, "status");
    if (300.0..400.0).contains(&status)
        || input.get("redirected") == Some(&Value::Bool(true))
        || input.get("type") == Some(&json!("opaqueredirect"))
        || (input.get("url") != Some(&json!("")) && input.get("url") != input.get("endpoint"))
    {
        return json!("reject");
    }
    json!(if status == 204.0 {
        "accept"
    } else if (200.0..300.0).contains(&status) {
        "read"
    } else {
        "retry"
    })
}

/// Drive the export retry loop through named Fetch, clock, entropy and delay effects.
pub async fn send(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    send_with(input, |effect, value| host.call(effect, value, signal)).await
}

async fn send_with<F>(input: &Value, perform: impl Fn(&'static str, Value) -> F) -> Result<Value, HostError>
where
    F: Future<Output = Result<Value, HostError>>,
{
    let bytes = string(input.get("body")).len();
    if u64::try_from(bytes).unwrap_or(u64::MAX) > integer(input, "maxBatchBytes") {
        return Ok(ack(false, false));
    }
    let attempts = integer(input, "maxAttempts").min(MAX_SAFE_INTEGER);
    for attempt in 1..=attempts {
        let reply = perform("attempt", Value::Null).await?;
        match disposition(&reply, input.get("id")) {
            Disposition::Accept => return Ok(ack(true, false)),
            Disposition::Reject => return Ok(ack(false, false)),
            Disposition::Retry if attempt == attempts => return Ok(ack(false, true)),
            Disposition::Retry => {
                let delay = retry_delay(&perform, (input, attempt), &reply).await?;
                perform("delay", delay).await?;
            }
        }
    }
    Ok(ack(false, true))
}

enum Disposition {
    Accept,
    Reject,
    Retry,
}

fn disposition(reply: &Value, id: Option<&Value>) -> Disposition {
    match string(reply.get("kind")) {
        "accept" => Disposition::Accept,
        "read" => {
            let parsed = serde_json::from_str::<Value>(string(reply.get("body"))).ok();
            if parsed.as_ref().and_then(|value| value.get("acceptedBatchId")) == id {
                Disposition::Accept
            } else {
                Disposition::Reject
            }
        }
        "retry" if !retryable_status(number(reply, "status")) => Disposition::Reject,
        "retry" | "network" => Disposition::Retry,
        _ => Disposition::Reject,
    }
}

fn retryable_status(status: f64) -> bool {
    matches!(status, 408.0 | 425.0 | 429.0) || (500.0..=599.0).contains(&status)
}

async fn retry_delay<F>(
    perform: &impl Fn(&'static str, Value) -> F,
    (input, attempt): (&Value, u64),
    reply: &Value,
) -> Result<Value, HostError>
where
    F: Future<Output = Result<Value, HostError>>,
{
    if let Some(retry_after) = reply.get("retryAfter").and_then(Value::as_str) {
        let trimmed = crate::provider_http::policy::js_trim(retry_after);
        if let Some(seconds) = decimal_seconds(trimmed) {
            return Ok(json!((seconds * 1000.0).min(60_000.0)));
        }
        let date = perform("parseDate", json!(trimmed)).await?;
        if let Some(date) = date.as_f64() {
            let now = reply.get("now").and_then(Value::as_f64);
            return Ok(now.map_or(Value::Null, |now| json!((date - now).clamp(0.0, 60_000.0))));
        }
    }
    let exponent = i32::try_from(attempt.saturating_sub(1)).unwrap_or(i32::MAX);
    let scaled = number(input, "baseDelayMs") * 2.0_f64.powi(exponent);
    let cap = if scaled.is_nan() {
        scaled
    } else {
        scaled.min(number(input, "maxDelayMs"))
    };
    let random = perform("random", Value::Null).await?;
    Ok(json!(
        (cap * random.as_f64().unwrap_or_default().clamp(0.0, 1.0)).floor()
    ))
}

fn decimal_seconds(value: &str) -> Option<f64> {
    let (whole, fraction) = value.split_once('.').map_or((value, None), |(a, b)| (a, Some(b)));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if digits(whole) && fraction.is_none_or(digits) {
        value.parse().ok()
    } else {
        None
    }
}

fn number(value: &Value, key: &str) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or_default()
}

fn integer(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or_default()
}

fn ack(accepted: bool, retryable: bool) -> Value {
    json!({ "accepted": accepted, "retryable": retryable })
}
