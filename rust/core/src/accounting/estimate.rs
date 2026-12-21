//! Deadline and cancellation for an application-supplied usage estimator.
use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde_json::{Value, json};
use std::{future::poll_fn, pin::pin, task::Poll};

pub async fn estimate(
    host: &impl Host,
    input: Value,
    timeout_ms: u64,
    signal: &AbortSignal,
) -> Result<Value, HostError> {
    let mut callback = pin!(signal.race(host.call("estimateUsage", input, signal)));
    let mut timer = pin!(signal.race(host.sleep(timeout_ms, signal)));
    poll_fn(|context| {
        if let Poll::Ready(result) = callback.as_mut().poll(context) {
            return Poll::Ready(result);
        }
        match timer.as_mut().poll(context) {
            Poll::Ready(result) => Poll::Ready(result.and(Err(HostError::Timeout))),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

pub fn task(timeout_ms: u32, sync: SyncEffects) -> BridgeTask {
    BridgeTask::new(sync, |host, signal| async move {
        estimate(&host, Value::Null, u64::from(timeout_ms), &signal)
            .await
            .map_err(|error| match error {
                HostError::Timeout => json!({ "usageEstimationTimeout": true }),
                error => callback_error(error),
            })
    })
}
