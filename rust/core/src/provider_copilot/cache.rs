//! Admission and publication for a credential-keyed token cache.
use super::{number, should_exchange};
use crate::{
    io::{AbortSignal, Host as EffectHost},
    provider_http::policy::{Fault, Host},
};
use serde_json::{Value, json};

pub(crate) fn admit(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let cached = host.call("cachedSource", Value::Null)?;
    if cached.is_object()
        && cached.get("token") == input.get("token")
        && cached.get("revision") == input.get("revision")
    {
        let now = host.call("now", Value::Null)?;
        let expiry = host.call("expiry", Value::Null)?;
        if !should_exchange(Some(&expiry), number(Some(&now)), number(input.get("marginMs"))) {
            return host.call("reuse", Value::Null);
        }
    }
    let inflight = host.call("inflight", Value::Null)?;
    if input.get("token") == Some(&inflight) {
        return host.call("join", Value::Null);
    }
    let generation = host.call("generation", Value::Null)?.as_u64().unwrap_or_default();
    host.call("start", json!(generation.saturating_add(1)))
}

pub(crate) fn publish(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if host.call("generation", Value::Null)? == *input {
        host.call("publish", Value::Null)?;
    }
    Ok(Value::Null)
}

pub(crate) fn clear(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    if host.call("generation", Value::Null)? == *input {
        host.call("clear", Value::Null)?;
    }
    Ok(Value::Null)
}

pub(super) async fn exchange(
    host: &impl EffectHost,
    signal: &AbortSignal,
    batch_settlement: bool,
) -> Result<Value, Value> {
    let result = host.call("exchange", Value::Null, signal).await;
    if batch_settlement {
        let settled = host.call("settle", Value::Bool(result.is_ok()), signal).await;
        return result.and(settled).map_err(super::http::effect_error);
    }
    let result = match result {
        Ok(_) => host.call("publish", Value::Null, signal).await,
        Err(error) => Err(error),
    };
    let cleared = host.call("clear", Value::Null, signal).await;
    result.and(cleared).map_err(super::http::effect_error)
}
