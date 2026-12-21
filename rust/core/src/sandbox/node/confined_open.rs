//! Confined file acquisition with host-owned descriptors.

use crate::io::{AbortSignal, Host, HostError};
use serde_json::Value;

/// The caller reads or writes the acquired descriptor on the host.
#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Write,
}

/// Drive filesystem operations in order, releasing any acquired descriptor on error.
///
/// Each task owns one descriptor slot. The host returns its opaque handle to the
/// caller after `Open`. The host only reports the facts consumed here.
pub async fn run(host: &impl Host, signal: &AbortSignal, action: Action) -> Result<(), HostError> {
    effect(host, signal, "captureParent").await?;
    effect(host, signal, "assertWritable").await?;
    let no_follow = effect(host, signal, "noFollow").await? == true;
    if !no_follow && effect(host, signal, "linkPresent").await? == true {
        return Err(denied());
    }
    if effect(host, signal, "open").await? == false {
        return Err(denied());
    }

    let parent = effect(host, signal, "sameParent").await;
    if !matches!(parent, Ok(Value::Bool(true))) {
        effect(host, signal, "discard").await?;
        parent?;
        return Err(denied());
    }

    if matches!(action, Action::Write) {
        let result = effect(host, signal, "write").await;
        effect(host, signal, "close").await?;
        result?;
    }
    Ok(())
}

fn denied() -> HostError {
    HostError::Callback(serde_json::json!({ "confinedOpenDenied": true }))
}

async fn effect(host: &impl Host, signal: &AbortSignal, action: &str) -> Result<Value, HostError> {
    host.call(action, Value::Null, signal).await
}
