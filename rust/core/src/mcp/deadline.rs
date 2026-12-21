use serde_json::Value;
use std::{future::Future, pin::pin, task::Poll};

use crate::io::{AbortSignal, Host};

use super::{JsonField, effects::call};

pub(super) async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let timeout = input.field("timeoutMs").as_u64().unwrap_or_default();
    let outcome = {
        let mut timer = pin!(host.sleep(timeout, signal));
        let mut operation = pin!(call(host, "operation", Value::Null, signal));
        std::future::poll_fn(|cx| {
            let deadline = timer.as_mut().poll(cx);
            match operation.as_mut().poll(cx) {
                Poll::Ready(result) => Poll::Ready(Some(result)),
                Poll::Pending if deadline.is_ready() => Poll::Ready(None),
                Poll::Pending => Poll::Pending,
            }
        })
        .await
    };
    match outcome {
        Some(result) => result,
        None => call(host, "expire", Value::Null, signal).await,
    }
}
