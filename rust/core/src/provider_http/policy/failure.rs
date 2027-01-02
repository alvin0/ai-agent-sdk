use super::string;
use serde_json::{Map, Value, json};

const NETWORK: &[&str] = &[
    "ECONNRESET",
    "ECONNREFUSED",
    "ECONNABORTED",
    "EPIPE",
    "ENOTFOUND",
    "EAI_AGAIN",
    "ETIMEDOUT",
    "UND_ERR_SOCKET",
    "UND_ERR_CONNECT_TIMEOUT",
];

pub(crate) const FAILURE_FIELDS: [&str; 5] = ["message", "code", "status", "providerRetryAfterMs", "requestId"];

pub(super) fn normalize(input: &Value) -> Value {
    let outer = input.get(0).unwrap_or(&Value::Null);
    let code = outer.get("code");
    let carried = outer.get("failure");
    let network = input.get(2) == Some(&Value::Bool(true)) && carried.is_none() && NETWORK.contains(&string(code));
    if (code.is_none() && carried.is_none()) || network {
        return json!({ "message": string(input.get(1)), "code": "TRANSPORT" });
    }
    let valid = carried
        .and_then(Value::as_object)
        .filter(|failure| failure.get("code") == code && valid_envelope(failure));
    if let Some(failure) = valid {
        let mut result = Map::new();
        for key in FAILURE_FIELDS {
            if let Some(value) = failure.get(key) {
                result.insert(key.to_owned(), value.clone());
            }
        }
        Value::Object(result)
    } else {
        invalid()
    }
}

fn invalid() -> Value {
    json!({ "message": "provider supplied an invalid failure envelope", "code": "UNKNOWN" })
}

fn valid_envelope(failure: &Map<String, Value>) -> bool {
    bounded(failure.get("code"), 128)
        && bounded(failure.get("message"), 2048)
        && failure.get("status").is_none_or(valid_status)
        && failure
            .get("providerRetryAfterMs")
            .is_none_or(|value| value.as_f64().is_some_and(|n| n > 0.0))
        && failure.get("requestId").is_none_or(|value| bounded(Some(value), 1024))
}

/// Apply the same bounds before recording the attempt and exposing its failure.
/// The original ModelError is the inner cause in bindings that expose an error chain.
pub(in crate::provider_http) fn normalize_attempt(error: &mut Value) {
    let Some(failure) = error.as_object_mut() else { return };
    if !failure.contains_key("providerHttpError")
        || failure.contains_key("normalize")
        || matches!(string(failure.get("code")), "TIMEOUT" | "ABORTED")
        || valid_envelope(failure)
    {
        return;
    }
    let mut supplied = Map::new();
    for key in ["message", "code", "status", "providerRetryAfterMs", "requestId"] {
        if let Some(value) = failure.remove(key) {
            supplied.insert(key.to_owned(), value);
        }
    }
    failure.insert("supplied".into(), Value::Object(supplied));
    if let Value::Object(fields) = invalid() {
        failure.extend(fields);
    }
}

fn valid_status(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|n| n.fract() == 0.0 && (100.0..=599.0).contains(&n))
}

fn bounded(value: Option<&Value>, bound: usize) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty() && s.len() <= bound)
}

pub(in crate::provider_http) fn safe(input: &Value) -> Value {
    let mut result = json!({
        "type": "ModelError",
        "message": "provider attempt failed; inspect the stable code and request ID",
    });
    if let Some(object) = result.as_object_mut() {
        let code = string(input.get("code")).as_bytes();
        if code.len() <= 128
            && code.first().is_some_and(u8::is_ascii_uppercase)
            && code
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
            && let Some(code) = input.get("code")
        {
            object.insert("code".into(), code.clone());
        }
        if let Some(status) = input.get("status") {
            object.insert("status".into(), status.clone());
        }
    }
    result
}

pub(super) fn http(operation: &str, input: &Value, host: &mut super::Host<'_>) -> Result<Value, super::Fault> {
    use super::super::failure;
    let value = string(input.get(0));
    Ok(match operation {
        "httpErrorCode" => {
            let status = input.get(0).and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok());
            status.map_or_else(
                || json!(format!("HTTP_{}", input.get(0).unwrap_or(&Value::Null))),
                |status| json!(failure::code(status, string(input.get(1)))),
            )
        }
        "parseErrorBody" => {
            let (message, detail) = failure::parse(value);
            json!({ "message": message, "detail": detail })
        }
        "requestId" => {
            for name in ["request-id", "x-request-id", "x-requestid", "cf-ray"] {
                let value = host.call("get", json!(name))?;
                if !string(Some(&value)).is_empty() {
                    return Ok(value);
                }
            }
            Value::Null
        }
        "retryAfter" => {
            let amount = retry_after_ms(value, |text| {
                let epoch = host.call("parseDate", json!(text))?.as_f64().unwrap_or(f64::NAN);
                let now = host.call("now", Value::Null)?.as_f64().unwrap_or(f64::NAN);
                Ok::<_, super::Fault>(epoch - now)
            })?;
            json!(amount)
        }
        _ => json!(
            value
                .split(';')
                .next()
                .map(super::js_trim)
                .is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
        ),
    })
}

fn retry_after_ms<E>(text: &str, date: impl FnOnce(&str) -> Result<f64, E>) -> Result<Option<f64>, E> {
    let text = super::js_trim(text);
    let amount = if text.is_empty() {
        return Ok(None);
    } else if text.bytes().all(|c| c.is_ascii_digit()) {
        text.parse::<f64>().unwrap_or(f64::NAN) * 1000.0
    } else {
        date(text)?
    };
    Ok((amount.is_finite() && amount > 0.0).then_some(amount))
}

/// Parse a Retry-After duration or HTTP date, including obsolete forms and ISO timestamps.
/// Dates without offsets use UTC. Expired or malformed values have no delay.
pub fn retry_after(text: &str, now: std::time::SystemTime) -> Option<std::time::Duration> {
    let amount = retry_after_ms(text, |text| {
        let raw = crate::provider_http::call::http_date_ms(text).ok_or(())?;
        let ms = u64::try_from(raw).map_err(|_| ())?;
        let epoch = std::time::SystemTime::UNIX_EPOCH
            .checked_add(std::time::Duration::from_millis(ms))
            .ok_or(())?;
        Ok::<_, ()>(epoch.duration_since(now).map_err(|_| ())?.as_secs_f64() * 1000.0)
    })
    .ok()??;
    std::time::Duration::try_from_secs_f64(amount / 1000.0).ok()
}
