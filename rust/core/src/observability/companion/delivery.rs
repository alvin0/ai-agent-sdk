use crate::io::{AbortSignal, Host, HostError};
use serde_json::Value;

pub async fn deliver(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("journal.stage", Value::Null, signal).await?;
    host.call("journal.checkAbort", Value::Null, signal).await?;
    host.call("journal.enqueue", Value::Null, signal).await?;
    host.call("journal.checkAbort", Value::Null, signal).await
}

pub async fn commit(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("journal.sync", Value::Null, signal).await?;
    host.call("journal.accept", Value::Null, signal).await?;
    let result = persist(host, signal).await;
    if result.is_err() {
        host.call("journal.rollback", Value::Null, signal).await?;
    }
    result
}

async fn persist(host: &impl Host, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("journal.persist", Value::Null, signal).await?;
    host.call("journal.cleanup", Value::Null, signal).await
}
