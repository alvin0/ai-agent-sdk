//! Async iterator compatibility for the standalone concurrency utility.
use crate::embedding::limiter::{EmbeddingFinish, EmbeddingLimiter};
use crate::io::{
    AbortSignal, Host, HostError, Value,
    bridge::{BridgeTask, SyncEffects},
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde::Deserialize;
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    task::{Poll, Waker},
};

#[derive(Deserialize)]
struct Input {
    limit: u32,
}

async fn run(host: &impl Host, input: Input) -> Result<Value, Value> {
    let driver = Driver {
        host,
        signal: AbortSignal::default(),
        state: RefCell::new(EmbeddingLimiter::default()),
        failure: RefCell::new(None),
        lock: PullLock::default(),
        ticket: Cell::new(0),
        early: Cell::new(false),
    };
    let mut workers: FuturesUnordered<_> = (0..input.limit).map(|_| driver.worker()).collect();
    while workers.next().await.is_some() {}
    drop(workers);
    let finish = driver.state.borrow().finish();
    if !driver.early.get() && finish != EmbeddingFinish::Exhausted {
        let _ = call(host, "close", Value::Null, &driver.signal).await;
    }
    if let Some(error) = driver.failure.into_inner() {
        return Err(error);
    }
    Ok(json!({
        "started": driver.state.borrow().started(),
        "aborted": finish == EmbeddingFinish::Aborted,
    }))
}

struct Driver<'a, H> {
    host: &'a H,
    signal: AbortSignal,
    state: RefCell<EmbeddingLimiter>,
    failure: RefCell<Option<Value>>,
    lock: PullLock,
    ticket: Cell<u32>,
    early: Cell<bool>,
}

impl<H: Host> Driver<'_, H> {
    async fn effect(&self, name: &str, value: Value) -> Result<Value, Value> {
        call(self.host, name, value, &self.signal).await
    }

    async fn aborted(&self, early: bool) -> Result<Option<bool>, Value> {
        let result = self.effect("aborted", json!(early)).await?;
        if result.is_null() {
            self.early.set(true);
        }
        Ok(result.as_bool())
    }

    fn step(&self, phase: u8, observed: bool) -> bool {
        self.state.borrow_mut().step(phase, observed).unwrap_or_default()
    }

    fn fail(&self, error: Value) {
        if self.step(6, false) {
            *self.failure.borrow_mut() = Some(error);
        }
    }

    async fn worker(&self) {
        while self.step(0, false) {
            let Ok(Some(aborted)) = self.aborted(true).await else {
                return;
            };
            if !self.step(1, aborted) {
                return;
            }
            let ticket = match self.pull().await {
                Ok(Some(ticket)) => ticket,
                Ok(None) => continue,
                Err(error) => {
                    self.fail(error);
                    return;
                }
            };
            if !self.step(5, false) {
                return;
            }
            let Ok(Some(aborted)) = self.aborted(true).await else {
                return;
            };
            let ordinal = self.state.borrow_mut().dispatch(aborted);
            if ordinal < 0.0 {
                return;
            }
            if let Err(error) = self.effect("run", json!([ticket, ordinal])).await {
                self.fail(error);
                return;
            }
        }
    }

    async fn pull(&self) -> Result<Option<u32>, Value> {
        let _guard = self.lock.acquire().await;
        if !self.step(0, false) || !self.step(2, self.aborted(false).await? == Some(true)) {
            return Ok(None);
        }
        let ticket = self.ticket.get();
        self.ticket.set(ticket + 1);
        self.effect("next", json!(ticket)).await?;
        if !self.step(3, self.aborted(false).await? == Some(true)) {
            return Ok(None);
        }
        let done = self.effect("claim", json!(ticket)).await? == true;
        Ok(self.step(4, done).then_some(ticket))
    }
}

#[derive(Default)]
struct PullLock {
    occupied: Cell<bool>,
    waiting: RefCell<Vec<Waker>>,
}

impl PullLock {
    async fn acquire(&self) -> PullGuard<'_> {
        poll_fn(|context| {
            if !self.occupied.replace(true) {
                return Poll::Ready(PullGuard(self));
            }
            let mut waiting = self.waiting.borrow_mut();
            if !waiting.iter().any(|waker| waker.will_wake(context.waker())) {
                waiting.push(context.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

struct PullGuard<'a>(&'a PullLock);

impl Drop for PullGuard<'_> {
    fn drop(&mut self) {
        self.0.occupied.set(false);
        for waker in self.0.waiting.take() {
            waker.wake();
        }
    }
}

/// Create the independent iterable limiter used by runBatchesWithConcurrency.
pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = crate::js_json_utf16::from_host(input)?;
    Ok(BridgeTask::new(
        sync,
        move |host, _| async move { run(&host, input).await },
    ))
}

async fn call(host: &impl Host, name: &str, payload: Value, signal: &AbortSignal) -> Result<Value, Value> {
    host.call(name, payload, signal).await.map_err(effect_fault)
}

fn effect_fault(error: HostError) -> Value {
    match error {
        HostError::Callback(cause) | HostError::Aborted(cause) => cause,
        error => json!({"message":error.to_string()}),
    }
}
