use super::{race, setup_error};
use crate::io::{AbortSignal, Host, HostError, bridge::BridgeHost};
use serde_json::{Value, json};
use std::{
    future::{Future, poll_fn},
    task::Poll,
};

pub(super) fn response_order(input: &Value) -> crate::io::bridge::ResponseOrder {
    use crate::io::bridge::ResponseOrder;
    if input.pointer("/copilot/device").and_then(Value::as_str) == Some("token") {
        return ResponseOrder::FinalRead;
    }
    match input.get("operation").and_then(Value::as_str) {
        Some("codexExchange") if input.get("mode").and_then(Value::as_str) == Some("text") => ResponseOrder::FinalRead,
        Some("providerCallback")
            if matches!(
                input.get("name").and_then(Value::as_str),
                Some("storeCommit" | "storeWrite")
            ) =>
        {
            ResponseOrder::Commit
        }
        _ => ResponseOrder::Interruptible,
    }
}

pub(super) async fn run(host: BridgeHost, signal: AbortSignal, input: Value) -> Result<Value, Value> {
    if let Some(plan) = input.get("copilot") {
        return crate::provider_copilot::run(&host, &signal, plan).await;
    }
    match input.get("operation").and_then(Value::as_str) {
        Some(operation) if operation.starts_with("codex") => {
            crate::provider_codex::run(operation, &input, &host, &signal).await
        }
        Some("providerCallback") => {
            let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
            signal
                .race(host.call(name, Value::Null, &signal))
                .await
                .map_err(setup_error)
        }
        Some("antigravity.translate") => {
            crate::provider_antigravity::translate(&host, &signal, async |chunk, signal| host.emit(chunk, signal).await)
                .await
        }
        Some(operation) if operation.starts_with("antigravity.") => {
            crate::provider_antigravity::run(&host, &signal, &input).await
        }
        Some("gemini.credential") => crate::provider_gemini::credential(&host, &signal, &input).await,
        Some("idleGuard") => super::idle::guard(&host, &signal, &input).await,
        Some("cancelSse" | "closeIdle") => close_stream(&host, &signal, &input).await,
        _ => run_operation(&host, &signal, &input).await.map_err(setup_error),
    }
}

pub async fn run_operation(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, HostError> {
    match input.get("operation").and_then(Value::as_str) {
        Some("resolveAuth") => resolve_auth(host, signal, input).await,
        Some("configuredConnection") => super::configured::connect(host, signal, input).await,
        Some("configuredCatalog") => super::configured::catalog(host, signal).await,
        Some("observe") => observe(host, signal).await,
        Some("refresh") => refresh(host, signal).await,
        Some("loginId") => {
            if let Some(id) = input.get("loginId").filter(|value| !value.is_null()) {
                return Ok(id.clone());
            }
            let bytes = host.call("digest", Value::Null, signal).await?;
            Ok(super::policy::hex_digest(Some(&bytes)))
        }
        _ => Err(HostError::Other("Unknown provider HTTP host operation".into())),
    }
}

pub(super) async fn resolve_auth(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, HostError> {
    let count = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    let mut pending: Vec<_> = (0..count)
        .map(|index| (Box::pin(host.call("scheme", json!(index), signal)), None))
        .collect();
    let resolved: Vec<Value> = signal
        .race(poll_fn(|cx| {
            let mut waiting = false;
            for (future, value) in &mut pending {
                if value.is_some() {
                    continue;
                }
                match future.as_mut().poll(cx) {
                    Poll::Pending => waiting = true,
                    Poll::Ready(Ok(output)) => *value = Some(output),
                    Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                }
            }
            if waiting {
                return Poll::Pending;
            }
            Poll::Ready(Ok(pending.iter_mut().filter_map(|(_, value)| value.take()).collect()))
        }))
        .await?;
    Ok(json!(resolved))
}

async fn observe(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    let observed = host.call("start", Value::Null, signal).await?.as_bool() == Some(true);
    let result = host.call("work", Value::Null, signal).await;
    if observed {
        let payload = match &result {
            Ok(_) => json!({ "status": "success" }),
            Err(HostError::Callback(error)) => json!({ "status": "error", "error": error }),
            Err(_) => json!({ "status": "error" }),
        };
        host.call("end", payload, signal).await?;
    }
    result
}

async fn refresh(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("wait", Value::Null, &AbortSignal::default()).await?;
    if let Some(reason) = signal.reason() {
        return Err(HostError::Aborted(reason));
    }
    host.call("work", Value::Null, signal).await
}

async fn close_stream(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    let timeout = input.get("timeout").and_then(Value::as_u64).unwrap_or(30_000);
    match race(host.call("cancel", Value::Null, signal), host.sleep(timeout, signal)).await {
        Ok(result) => result.map_err(setup_error),
        Err(Ok(())) => {
            if let Some(display) = input.get("displayName").and_then(Value::as_str) {
                Err(super::failure::error(
                    "MODEL_TEARDOWN_TIMEOUT",
                    format!("{display} stream teardown exceeded {timeout}ms"),
                ))
            } else {
                Err(json!({
                    "providerHttpError": true,
                    "message": format!("SSE body ignored cancellation for more than {timeout}ms"),
                }))
            }
        }
        Err(Err(error)) => Err(setup_error(error)),
    }
}
