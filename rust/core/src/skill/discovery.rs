use crate::io::{
    AbortSignal, Host,
    bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Discovery {
    count: usize,
    empty: bool,
}

pub async fn run(host: &impl Host, input: Discovery, signal: &AbortSignal) -> PolicyResult {
    if input.empty {
        return host
            .call("catalog.empty", Value::Null, signal)
            .await
            .map_err(callback_error);
    }
    for index in 0..input.count {
        let slot = json!(index);
        let kind = host
            .call("catalog.source", slot.clone(), signal)
            .await
            .map_err(callback_error)?;
        let callback = match kind.as_str() {
            Some("skill") => "catalog.direct",
            Some("runtime") => "catalog.runtime",
            _ => "catalog.legacy",
        };
        host.call(callback, slot, signal).await.map_err(callback_error)?;
    }
    host.call("catalog.commit", Value::Null, signal)
        .await
        .map_err(callback_error)
}

pub(super) fn commit(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let allowed = input.as_array().map_or(&[][..], Vec::as_slice);
    let mut missing = Vec::new();
    for id in allowed {
        if host("exists", id.clone())?.as_bool() != Some(true) {
            missing.extend(id.as_str());
        }
    }
    if !missing.is_empty() {
        let plural = if missing.len() == 1 { "" } else { "s" };
        return Err(policy_fault(
            "Error",
            format!("configured skill{plural} not available: {}", missing.join(", ")),
        ));
    }
    let active = host("active", Value::Null)?;
    for id in active.as_array().into_iter().flatten() {
        if host("matches", id.clone())?.as_bool() != Some(true) {
            host("retire", id.clone())?;
        }
    }
    host("publish", Value::Null)
}
