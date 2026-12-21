use crate::routing::constants::{AUTH_COOLDOWN_MS, QUOTA_COOLDOWN_MS, RATE_LIMIT_COOLDOWN_MS, TRANSIENT_COOLDOWN_MS};
use crate::{
    io::{AbortSignal, Host, Value, bridge::callback_error},
    routing::{FailoverClassification, classify_failure},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Discovery {
    List,
    Resolve,
    Prepare,
}

pub async fn discover(
    host: &impl Host,
    signal: &AbortSignal,
    discovery: Discovery,
    order: Vec<u32>,
) -> Result<Value, Value> {
    let mut failure = None;
    let mut tried = Vec::new();
    for member in order {
        tried.push(member);
        let cause = match host.call("member", json!(member), signal).await {
            Ok(value) if !value.is_null() => return Ok(value),
            Ok(_) => continue,
            Err(error) => callback_error(error),
        };
        if host
            .call("aborted", Value::Null, signal)
            .await
            .map_err(callback_error)?
            == json!(true)
        {
            return Err(cause);
        }
        match discovery {
            Discovery::List => continue,
            Discovery::Resolve => {
                failure = Some(cause);
                continue;
            }
            Discovery::Prepare => {}
        }
        let eligible = host
            .call("eligible", Value::Null, signal)
            .await
            .map_err(callback_error)?;
        if eligible != json!(true) {
            if failure.is_none() {
                return Err(cause);
            }
            continue;
        }
        failure.get_or_insert(cause);
        host.call("trip", json!({ "member": member, "tried": tried }), signal)
            .await
            .map_err(callback_error)?;
    }
    match discovery {
        Discovery::List => Ok(Value::Null),
        _ => Err(failure.unwrap_or(Value::Null)),
    }
}

pub fn cooldown(code: &str, requested: f64) -> f64 {
    match classify_failure(code) {
        FailoverClassification::Authentication => f64::from(AUTH_COOLDOWN_MS),
        FailoverClassification::Quota if requested.is_nan() => f64::from(QUOTA_COOLDOWN_MS),
        FailoverClassification::RateLimit if requested.is_nan() => f64::from(RATE_LIMIT_COOLDOWN_MS),
        FailoverClassification::Quota | FailoverClassification::RateLimit => requested,
        _ => f64::from(TRANSIENT_COOLDOWN_MS),
    }
}
