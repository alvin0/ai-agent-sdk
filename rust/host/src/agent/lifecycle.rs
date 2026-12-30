//! Keep every selected handler alive across interrupted reads, and wake when all of them have returned.
use super::{
    SessionBuilder,
    agent::{HookBatch, HookReply},
    callbacks::{Handlers, Task},
};
use crate::{Cancel, Error, Hook, HookInput, HookOutput, core::run_engine::Completion};
use std::{
    future::{Future, poll_fn},
    task::Poll,
};

type Callback = Box<dyn Fn(HookInput) -> Task<Result<HookOutput, Error>> + Send + Sync>;

#[derive(Default)]
pub(super) struct Lifecycle(Vec<(Hook, Callback)>);

impl SessionBuilder {
    /// Add one lifecycle handler. Matches run concurrently, and results are applied in registration order.
    /// No lifecycle callbacks run by default.
    pub fn lifecycle_hook<F, Fut>(mut self, hook: Hook, callback: F) -> Self
    where
        F: Fn(HookInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<HookOutput, Error>> + Send + 'static,
    {
        self.handlers
            .lifecycle
            .0
            .push((hook, Box::new(move |input| Box::pin(callback(input)))));
        self
    }
}

pub(super) struct Scope(pub(super) Cancel);

impl Scope {
    fn finish<T>(self, outcome: Result<T, tokio::time::error::Elapsed>) -> Option<T> {
        if outcome.is_err() {
            self.0.cancel("lifecycle hook timed out");
        }
        outcome.ok()
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.0.cancel("lifecycle callback scope closed");
    }
}

impl Handlers {
    pub(super) fn registrations(&self) -> Vec<Hook> {
        self.lifecycle.0.iter().map(|(hook, _)| hook.clone()).collect()
    }

    pub(super) fn fire(&self, mut batch: HookBatch) -> Result<Task<Completion>, Error> {
        let mut tasks = Vec::with_capacity(batch.calls.len());
        for call in batch.calls.drain(..) {
            let (_, callback) = self
                .lifecycle
                .0
                .get(call.slot)
                .ok_or_else(|| Error::host("unknown lifecycle hook"))?;
            let scope = Scope(call.input.cancel.clone());
            let task = tokio::time::timeout(call.timeout, callback(call.input));
            let pending: Task<HookReply> = Box::pin(async move { call.ticket.resolve(scope.finish(task.await)) });
            tasks.push(Some(pending));
        }
        Ok(Box::pin(async move { batch.complete(collect(tasks).await) }))
    }
}

async fn collect(mut tasks: Vec<Option<Task<HookReply>>>) -> Vec<HookReply> {
    let mut completed = Vec::with_capacity(tasks.len());
    poll_fn(|cx| {
        for slot in &mut tasks {
            if let Some(task) = slot
                && let Poll::Ready(reply) = task.as_mut().poll(cx)
            {
                completed.push(reply);
                *slot = None;
            }
        }
        if completed.len() == tasks.len() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    completed
}
