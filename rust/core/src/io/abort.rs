use super::{Host, HostError, Value};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::{Future, poll_fn},
    rc::{Rc, Weak},
    task::Poll,
};

type Listener = Box<dyn FnOnce(Value)>;

#[derive(Default)]
struct State {
    reason: Option<Value>,
    next_id: u64,
    listeners: BTreeMap<u64, Listener>,
    parent: Option<ParentLink>,
}

struct ParentLink {
    signal: AbortSignal,
    _registration: AbortRegistration,
}

#[derive(Clone, Default)]
pub struct AbortSignal(Rc<RefCell<State>>);

#[derive(Clone, Default)]
pub struct AbortController(AbortSignal);

/// Keeps an abort callback registered until it fires or this handle is dropped.
#[must_use]
pub struct AbortRegistration {
    state: Weak<RefCell<State>>,
    id: u64,
}

impl Drop for AbortRegistration {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            let listener = state.borrow_mut().listeners.remove(&self.id);
            drop(listener);
        }
    }
}

impl AbortController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn signal(&self) -> AbortSignal {
        self.0.clone()
    }

    /// Forward parent cancellation. A local abort and the parent compete for the first reason.
    pub fn child(parent: &AbortSignal) -> Self {
        let child = Self::new();
        let weak = Rc::downgrade(&child.0.0);
        let registration = parent.on_abort(move |reason| {
            if let Some(state) = weak.upgrade() {
                Self(AbortSignal(state)).abort(reason);
            }
        });
        child.0.0.borrow_mut().parent = registration.map(|registration| ParentLink {
            signal: parent.clone(),
            _registration: registration,
        });
        child
    }

    pub fn abort(&self, reason: impl Into<Value>) {
        let reason = reason.into();
        let reason = self.0.reason().unwrap_or(reason);
        let (listeners, parent) = {
            let mut state = self.0.0.borrow_mut();
            if state.reason.is_some() {
                return;
            }
            state.reason = Some(reason.clone());
            (std::mem::take(&mut state.listeners), state.parent.take())
        };
        drop(parent);
        for listener in listeners.into_values() {
            listener(reason.clone());
        }
    }

    /// Drive this alongside the operation, typically on a controller linked to its parent's signal.
    pub async fn timeout_after(&self, host: &impl Host, ms: u64, reason: impl Into<Value>) -> Result<(), HostError> {
        let signal = self.signal();
        signal.race(host.sleep(ms, &signal)).await?;
        self.abort(reason);
        Ok(())
    }
}

impl AbortSignal {
    pub fn is_aborted(&self) -> bool {
        self.reason().is_some()
    }

    pub fn reason(&self) -> Option<Value> {
        let mut signal = self.clone();
        loop {
            let state = signal.0.borrow();
            if let Some(reason) = &state.reason {
                return Some(reason.clone());
            }
            let parent = state.parent.as_ref()?.signal.clone();
            drop(state);
            signal = parent;
        }
    }

    /// Call immediately if already aborted. Otherwise the returned handle owns the subscription.
    pub fn on_abort(&self, listener: impl FnOnce(Value) + 'static) -> Option<AbortRegistration> {
        if let Some(reason) = self.reason() {
            listener(reason);
            return None;
        }
        let mut state = self.0.borrow_mut();
        let id = state.next_id;
        state.next_id += 1;
        state.listeners.insert(id, Box::new(listener));
        Some(AbortRegistration {
            state: Rc::downgrade(&self.0),
            id,
        })
    }

    pub async fn aborted(&self) -> Value {
        let mut registration = None;
        poll_fn(|cx| {
            if let Some(reason) = self.reason() {
                return Poll::Ready(reason);
            }
            let waker = cx.waker().clone();
            registration = self.on_abort(move |_| waker.wake());
            Poll::Pending
        })
        .await
    }

    /// Stop polling and drop an in-flight effect when cancellation wins.
    pub async fn race<T>(&self, effect: impl Future<Output = Result<T, HostError>>) -> Result<T, HostError> {
        let mut effect = std::pin::pin!(effect);
        let mut abort = std::pin::pin!(self.aborted());
        poll_fn(|cx| {
            if let Poll::Ready(reason) = abort.as_mut().poll(cx) {
                return Poll::Ready(Err(HostError::Aborted(reason)));
            }
            let result = effect.as_mut().poll(cx);
            if let Some(reason) = self.reason() {
                return Poll::Ready(Err(HostError::Aborted(reason)));
            }
            result
        })
        .await
    }
}

#[cfg(test)]
mod tests;
