//! Local task and effect protocol for bindings driven by a JavaScript event loop.

mod completion;
mod delivery;
pub use delivery::{Delivery, ResponseOrder};
mod host;
pub mod policy;
mod queue;
mod sse;
mod sync;
pub mod sync_policy;

pub use completion::{EffectCompletion, EffectId, EncodedReply};
pub use host::{BridgeBody, BridgeHost};
pub use policy::{PolicyEffect, PolicyResult, policy_fault, run_policy};
pub use queue::{Effect, Op};
pub use sse::sse_collect;
pub use sync::SyncEffects;

use super::{AbortController, AbortSignal, Host, HostError, Value, executor::LocalTask};
use queue::{Queue, Reply};
use serde::Serialize;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PolicyReply<F> {
    Value(Value),
    Error(F),
}

impl<F> From<Result<Value, F>> for PolicyReply<F> {
    fn from(result: Result<Value, F>) -> Self {
        match result {
            Ok(value) => Self::Value(value),
            Err(error) => Self::Error(error),
        }
    }
}

type TaskResult = Result<Value, Value>;
type TaskFuture = Pin<Box<dyn Future<Output = TaskResult>>>;

#[derive(Debug, Serialize)]
pub struct Step {
    pub ops: Vec<Op>,
    pub done: Option<TaskResult>,
}

pub struct BridgeTask {
    task: Option<LocalTask<TaskFuture>>,
    queue: Queue,
    abort: AbortController,
    join_utf16_surrogates: bool,
    response_order: ResponseOrder,
}

impl BridgeTask {
    pub fn new<F>(sync: SyncEffects, run: impl FnOnce(BridgeHost, AbortSignal) -> F) -> Self
    where
        F: Future<Output = TaskResult> + 'static,
    {
        let queue = Queue::default();
        let abort = AbortController::new();
        let host = BridgeHost::new(queue.clone(), sync);
        let future: TaskFuture = Box::pin(run(host, abort.signal()));
        Self {
            task: Some(LocalTask::new(future)),
            queue,
            abort,
            // JavaScript text can hold half of a character. Without this the text would fail or change.
            join_utf16_surrogates: true,
            response_order: ResponseOrder::default(),
        }
    }

    /// Select the ordering for a response. By default cancellation takes precedence.
    pub fn with_response_order(mut self, order: ResponseOrder) -> Self {
        self.response_order = order;
        self
    }

    /// Initialize the delivery state of this task's driver.
    pub fn delivery(&self) -> Delivery {
        Delivery::new(self.response_order)
    }

    /// Preserve individual JavaScript UTF-16 code units in a JSON callback.
    pub(crate) fn with_js_utf16(mut self, join_surrogates: bool) -> Self {
        self.join_utf16_surrogates = join_surrogates;
        self
    }

    /// Drive the task after a host completion or cancellation. A result is returned once.
    pub fn poll(&mut self) -> Step {
        let done = self
            .task
            .as_mut()
            .and_then(|task| match task.poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(done) => done,
                Poll::Pending => None,
            });
        Step {
            ops: self.queue.drain(),
            done,
        }
    }

    pub fn poll_json(&mut self) -> serde_json::Result<String> {
        let step = self.poll();
        self.serialize_step(&step)
    }

    /// Encode a single direct emit as a pair, with the regular step for all other effects.
    pub fn poll_direct_json(&mut self) -> serde_json::Result<String> {
        let step = self.poll();
        if step.done.is_none()
            && let [
                Op {
                    id,
                    effect: Effect::Emit(payload),
                },
            ] = step.ops.as_slice()
        {
            return self.serialize_step(&(*id, payload));
        }
        self.serialize_step(&step)
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn utf16_transport(&self) -> bool {
        self.join_utf16_surrogates
    }

    fn serialize_step(&self, step: &impl Serialize) -> serde_json::Result<String> {
        let json = serde_json::to_string(step)?;
        Ok(crate::js_json_utf16::decode_with(json, self.join_utf16_surrogates))
    }

    pub fn request_body(&self, id: u32) -> Option<Vec<u8>> {
        self.queue.request_body(id)
    }

    pub fn complete_json_text(&self, id: u32, json: &str) -> serde_json::Result<()> {
        self.complete_json(id, crate::js_json_utf16::from_host(json)?);
        Ok(())
    }

    pub fn fail_json(&self, id: u32, json: &str) -> serde_json::Result<()> {
        self.fail(id, crate::js_json_utf16::from_host(json)?);
        Ok(())
    }

    pub fn abort_json(&self, json: &str) -> serde_json::Result<()> {
        self.abort(crate::js_json_utf16::from_host(json)?);
        Ok(())
    }

    pub fn complete_json(&self, id: u32, value: Value) {
        self.queue.complete(id, Ok(Reply::Json(value)));
    }

    pub fn complete_bytes(&self, id: u32, bytes: Option<Vec<u8>>) {
        self.queue.complete(id, Ok(Reply::Bytes(bytes)));
    }

    pub fn fail(&self, id: u32, value: Value) {
        self.queue.fail(id, value);
    }

    pub fn cancel(&self, id: u32) {
        self.queue.abort(id, Value::Null);
    }

    pub fn abort(&self, reason: Value) {
        self.abort.abort(reason);
    }
}

impl Drop for BridgeTask {
    fn drop(&mut self) {
        drop(self.task.take());
        self.queue.clear();
    }
}

/// Run one named JSON callback through the same task bridge as protocol drivers.
pub fn call_host(callback: String, payload: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let payload = crate::js_json_utf16::from_host(payload)?;
    Ok(BridgeTask::new(sync, |host, signal| async move {
        host.call(&callback, payload, &signal).await.map_err(callback_error)
    }))
}

pub fn callback_error(error: HostError) -> Value {
    match error {
        HostError::Callback(cause) | HostError::Aborted(cause) => cause,
        error => serde_json::json!({ "message": error.to_string() }),
    }
}

#[cfg(test)]
mod tests;
