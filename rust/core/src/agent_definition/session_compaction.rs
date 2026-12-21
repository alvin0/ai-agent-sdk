use super::call;
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};

pub async fn run(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let mut started = false;
    let result: Result<(), Value> = async {
        call(host, signal, "prepare", Value::Null).await?;
        call(host, signal, "start", Value::Null).await?;
        started = true;
        call(host, signal, "compact", Value::Null).await?;
        call(host, signal, "end", json!({"status": "success"})).await?;
        Ok(())
    }
    .await;
    let failure = match result {
        Ok(()) => false,
        Err(error) => {
            let failure = call(host, signal, "failure", error.clone()).await? == Value::Bool(true);
            if started {
                let status = status(host, signal, true).await?;
                call(host, signal, "end", json!({"status": status, "error": error})).await?;
            }
            failure
        }
    };
    let status = status(host, signal, failure).await?;
    call(host, signal, "report", json!({"status": status, "completed": !failure})).await
}

async fn status(host: &impl Host, signal: &AbortSignal, failed: bool) -> Result<&'static str, Value> {
    if call(host, signal, "aborted", Value::Null).await? == Value::Bool(true) {
        return Ok("aborted");
    }
    Ok(if failed { "error" } else { "success" })
}
