//! Tool deadlines run through the host's timer effect.

use crate::io::{AbortSignal, Host, HostError, bridge};
use serde_json::Value;

pub async fn wait<H: Host>(host: &H, signal: &AbortSignal, milliseconds: u32) -> Result<(), HostError> {
    host.sleep(u64::from(milliseconds), signal).await
}

pub fn task(milliseconds: u32, sync: bridge::SyncEffects) -> bridge::BridgeTask {
    bridge::BridgeTask::new(sync, move |host, signal| async move {
        wait(&host, &signal, milliseconds)
            .await
            .map(|()| Value::Null)
            .map_err(bridge::callback_error)
    })
    .with_js_utf16(false)
}
