use serde_json::{Value, json};
use std::{future::Future, pin::pin, task::Poll};

use crate::io::{AbortController, AbortSignal, Host};

use super::{JsonField, dispatch::close_outcome, effects::call};

pub async fn close(host: &impl Host, input: &Value, abort: &AbortSignal) -> Result<Value, Value> {
    let cleanup = AbortController::new().signal();
    let timeout = input.field("timeoutMs").as_u64().unwrap_or_default();

    // Start every cleanup before cancellation can finish the reporting task.
    call(host, "startCleanup", Value::Null, &cleanup).await?;
    let aborted = {
        let mut timer = pin!(host.sleep(timeout, &cleanup));
        let mut interrupted = pin!(abort.aborted());
        let mut tasks = pin!(call(host, "waitCleanup", Value::Null, &cleanup));
        std::future::poll_fn(|cx| {
            let complete = tasks.as_mut().poll(cx).is_ready();
            if interrupted.as_mut().poll(cx).is_ready() {
                return Poll::Ready(true);
            }
            if complete || timer.as_mut().poll(cx).is_ready() {
                return Poll::Ready(false);
            }
            Poll::Pending
        })
        .await
    };
    let states = call(host, "cleanupStates", Value::Null, &cleanup).await?;
    Ok(close_outcome(
        &json!({"states": states, "aborted": aborted || abort.is_aborted()}),
    ))
}
