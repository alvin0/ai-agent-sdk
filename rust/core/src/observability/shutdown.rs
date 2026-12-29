use crate::io::{AbortSignal, Host, HostError, bridge::callback_error};
use serde_json::{Value, json};

pub(super) fn fail(result: &mut Value) {
    if let Some(fields) = result.as_object_mut() {
        fields.insert("complete".into(), Value::Bool(false));
    }
}

pub(super) fn order(count: u64) -> impl Iterator<Item = u64> {
    (0..count).rev()
}

/// Flush once, then close exporters in reverse registration order.
pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let mut result = host.call("flush", Value::Null, signal).await?;
    let count = input.as_u64().unwrap_or_default();
    for position in order(count) {
        if host.call("selectShutdown", json!(position), signal).await? != Value::Bool(true) {
            continue;
        }
        if let Err(error) = host.call("shutdownExporter", Value::Null, signal).await {
            host.call("recordShutdownFailure", callback_error(error), signal)
                .await?;
            fail(&mut result);
        }
    }
    Ok(result)
}
