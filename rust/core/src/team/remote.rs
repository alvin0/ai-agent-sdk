use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde_json::{Value, json};

/// Serialize a remote send behind its predecessor and bound the encoded result
/// before publishing the member's outcome.
pub async fn send_remote(host: &impl Host, max_bytes: f64, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("remote.ready", Value::Null, signal).await?;
    host.call("remote.start", Value::Null, signal).await?;
    let sent = host.call("remote.send", Value::Null, signal).await?;
    if sent
        .get("bytes")
        .and_then(Value::as_f64)
        .is_some_and(|bytes| bytes > max_bytes)
    {
        host.call("remote.oversize", Value::Null, signal).await?;
        return Err(HostError::Other("linked A2A result exceeds its byte limit".into()));
    }
    let succeeded = host.call("remote.succeeded", Value::Null, signal).await? == Value::Bool(true);
    host.call("remote.finish", json!(succeeded), signal).await
}

pub fn remote_task(max_bytes: f64, effects: SyncEffects) -> BridgeTask {
    BridgeTask::new(effects, move |host, signal| async move {
        send_remote(&host, max_bytes, &signal).await.map_err(callback_error)
    })
}
