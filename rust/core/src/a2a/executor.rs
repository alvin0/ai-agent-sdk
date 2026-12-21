use serde_json::{Value, json};

use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects},
};

pub fn task(sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, signal| async move { execute(&host, &signal).await }).with_js_utf16(false)
}

pub async fn execute(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let result = run(host, signal).await;
    let settled = match result {
        Ok(_) => Ok(Value::Null),
        Err(error) => fail(host, signal, error).await,
    };
    call(host, signal, "release", Value::Null).await?;
    settled
}

async fn run(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    for step in ["acquire", "publishWorking", "runSession", "succeed"] {
        call(host, signal, step, Value::Null).await?;
    }
    Ok(Value::Null)
}

async fn fail(host: &impl Host, signal: &AbortSignal, error: Value) -> Result<Value, Value> {
    let aborted = call(host, signal, "taskAborted", Value::Null).await? == true;
    let step = if aborted { "abort" } else { "fail" };
    call(host, signal, step, error.clone()).await?;
    if call(host, signal, "taskCanceled", Value::Null).await? != true {
        call(host, signal, "reportError", error.clone()).await?;
        call(host, signal, "publishFailure", error).await?;
    }
    Ok(Value::Null)
}

async fn call(host: &impl Host, signal: &AbortSignal, name: &str, payload: Value) -> Result<Value, Value> {
    host.call(name, payload, signal).await.map_err(|failure| match failure {
        HostError::Callback(cause) | HostError::Aborted(cause) | HostError::Network(cause) => cause,
        other => json!({ "message": other.to_string() }),
    })
}
