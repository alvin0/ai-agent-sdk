use super::{failure, race, setup_error};
use crate::io::{AbortSignal, Host, HostError, bridge::BridgeHost};
use serde_json::Value;
use std::time::Duration;

pub(super) async fn guard(host: &BridgeHost, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let timeout = input.get("timeout").and_then(Value::as_f64).unwrap_or(f64::INFINITY);
    let display = input.get("displayName").and_then(Value::as_str).unwrap_or_default();
    match race(expire(host, signal, timeout), progress(host, signal)).await {
        Ok(Ok(())) => Err(failure::error(
            "TIMEOUT",
            format!("{display} stream idle for more than {timeout}ms"),
        )),
        Ok(Err(error)) | Err(Err(error)) => Err(setup_error(error)),
        Err(Ok(())) => Ok(Value::Null),
    }
}

async fn expire(host: &impl Host, signal: &AbortSignal, timeout: f64) -> Result<(), HostError> {
    let mut remaining = timeout;
    loop {
        let sleep = Duration::try_from_secs_f64(remaining.clamp(0.0, 2_147_483_647.0) / 1_000.0)
            .ok()
            .and_then(|duration| u64::try_from(duration.as_millis()).ok())
            .unwrap_or_default();
        host.sleep(sleep, signal).await?;
        let last = host
            .call("activityTime", Value::Null, signal)
            .await?
            .as_f64()
            .unwrap_or(f64::NAN);
        remaining = timeout - (host.monotonic_ms() - last);
        if remaining <= 0.0 || remaining.is_nan() {
            return Ok(());
        }
    }
}

async fn progress(host: &BridgeHost, signal: &AbortSignal) -> Result<(), HostError> {
    loop {
        let value = host.call("next", Value::Null, signal).await?;
        if value.is_null() {
            return Ok(());
        }
        host.emit(value, signal).await?;
    }
}
