use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde_json::{Value, json};

/// Deliver one batch and verify the acknowledgment from the registered exporter.
pub async fn export(host: &impl Host, input: Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let expected = input.get("batchId").cloned().unwrap_or_default();
    let reply = host.call("export", input, signal).await?;
    Ok(json!(
        reply.get("batchId") == Some(&expected) && reply.get("accepted") == Some(&Value::Bool(true))
    ))
}

/// Start a deadline or invoke an exporter through the binding effect queue.
pub fn task(operation: &str, input: &str, effects: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = crate::js_json_utf16::from_host::<Value>(input)?;
    let operation = operation.to_owned();
    Ok(BridgeTask::new(effects, |host, signal| async move {
        match operation.as_str() {
            "deadline" => host
                .sleep(input.as_u64().unwrap_or_default(), &signal)
                .await
                .map(|()| Value::Null),
            "fetch.send" => super::companion::send(&host, &input, &signal).await,
            "journal.recover" => super::companion::recover(&host, input.as_bool().unwrap_or_default(), &signal).await,
            "testkit.embedding" => crate::testkit::run_embedding(&host, &signal).await,
            "testkit.generation" => super::companion::run_generation(&host, &signal).await,
            "browser.stage" | "browser.ack" | "browser.assign" => {
                super::companion::transact(&operation, &host, &input, &signal).await
            }
            "journal.deliver" => super::companion::deliver(&host, &signal).await,
            operation if operation.starts_with("journal.fs.") => {
                super::companion::filesystem::run(operation, &host, &input, &signal).await
            }
            "journal.commit" => super::companion::commit(&host, &signal).await,
            "export" => export(&host, input, &signal).await,
            "flush" => super::flush(&host, &input, &signal).await,
            "shutdown" => super::shutdown(&host, &input, &signal).await,
            "streamPull" | "streamTeardown" => crate::leaf::stream::watch(&host, &operation, &input, &signal).await,
            _ => Err(HostError::Other("unknown observability task".into())),
        }
        .map_err(callback_error)
    }))
}
