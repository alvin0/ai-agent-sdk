use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use crate::memory::records::prompt::Settlement;
use crate::run_engine::AttemptStatus;
use serde_json::{Value, json};

pub async fn persist(host: &impl Host, signal: &AbortSignal, request: &Value) -> Result<Value, Value> {
    let action = request.get("action").and_then(Value::as_str).unwrap_or_default();
    if call(host, signal, "logger", Value::Null).await? != Value::Bool(true) {
        return call(host, signal, "missingLogger", Value::Null).await;
    }
    call(host, signal, "start", json!(action)).await?;
    let operation = async {
        let status = call(host, signal, action, Value::Null).await?;
        if action == "load" && status.as_str() == Some("loaded") {
            call(host, signal, "materialize", Value::Null).await?;
        }
        let end = Settlement::select(action == "load", status.as_str());
        call(host, signal, "end", json!(end.completion())).await
    };
    match operation.await {
        Ok(value) => Ok(value),
        Err(error) => {
            let aborted = call(host, signal, "aborted", Value::Null).await? == Value::Bool(true);
            call(
                host,
                signal,
                "end",
                json!(AttemptStatus::turn_failure(true, aborted).label()),
            )
            .await?;
            Err(error)
        }
    }
}

pub fn objective(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.as_bool() != Some(true) {
        return Ok(Value::Null);
    }
    let first = host("first", Value::Null)?;
    let Some(mut sequence) = first.as_u64() else {
        return Ok(Value::Null);
    };
    if host("generation", Value::Null)?.as_u64() == Some(0) {
        return host("capture", first);
    }
    let mut previous = Vec::new();
    let mut offset = sequence;
    loop {
        let row = host("row", json!(offset))?;
        if row.is_null() {
            break;
        }
        if row.get("replaces").and_then(Value::as_u64) == Some(sequence)
            && let Some(next) = row.get("seq").and_then(Value::as_u64)
        {
            previous.push(sequence);
            sequence = next;
        }
        offset += 1;
    }
    if !previous.is_empty() {
        host("rewrite", json!([previous, sequence]))?;
    }
    host("capture", json!(sequence))
}
