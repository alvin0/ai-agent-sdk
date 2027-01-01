use super::super::{AbortSignal, HostError, HttpRequest, Value};
use serde::Serialize;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::poll_fn,
    rc::Rc,
    task::{Poll, Waker},
};

#[derive(Debug, Serialize)]
pub struct Op {
    pub id: u32,
    #[serde(flatten)]
    pub effect: Effect,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "payload", rename_all = "camelCase")]
pub enum Effect {
    Fetch {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        #[serde(rename = "hasBody")]
        has_body: bool,
    },
    Read {
        body: u32,
    },
    ReadRun {
        body: u32,
        #[serde(rename = "maxEmpty")]
        max_empty: usize,
    },
    DropBody,
    Sleep {
        ms: u64,
    },
    Call {
        callback: String,
        value: Value,
    },
    CallBytes {
        callback: String,
        #[serde(skip_serializing_if = "Value::is_null")]
        value: Value,
    },
    Emit(Value),
    EmitBatch(Vec<Value>),
    Abort(Value),
}

pub(super) enum Reply {
    Redirect(Option<u16>, Option<String>),
    Json(Value),
    Bytes(Option<Vec<u8>>),
}

type Response = Result<Reply, HostError>;

struct Pending {
    result: Option<Response>,
    waker: Option<Waker>,
    request_body: Option<Vec<u8>>,
    callback: bool,
    aborted: bool,
}

#[derive(Default)]
struct State {
    next_id: u32,
    ops: Vec<Op>,
    pending: BTreeMap<u32, Pending>,
}

#[derive(Clone, Default)]
pub(super) struct Queue(Rc<RefCell<State>>);

impl Queue {
    fn issue(&self, effect: Effect, request_body: Option<Vec<u8>>) -> Result<Operation, HostError> {
        let mut state = self.0.borrow_mut();
        let id = state.next_id;
        state.next_id = id
            .checked_add(1)
            .ok_or_else(|| HostError::Other("effect ids exhausted".into()))?;
        state.pending.insert(
            id,
            Pending {
                result: None,
                waker: None,
                request_body,
                callback: matches!(
                    effect,
                    Effect::Call { .. } | Effect::CallBytes { .. } | Effect::Emit(_) | Effect::EmitBatch(_)
                ),
                aborted: false,
            },
        );
        state.ops.push(Op { id, effect });
        Ok(Operation {
            id,
            queue: self.clone(),
        })
    }

    pub(super) async fn request(&self, effect: Effect, signal: &AbortSignal) -> Result<(u32, Reply), HostError> {
        self.request_with_body(effect, None, signal).await
    }

    pub(super) async fn fetch(&self, request: HttpRequest, signal: &AbortSignal) -> Result<(u32, Reply), HostError> {
        let HttpRequest {
            method,
            url,
            headers,
            body,
        } = request;
        let effect = Effect::Fetch {
            method,
            url,
            headers,
            has_body: body.is_some(),
        };
        self.request_with_body(effect, body, signal).await
    }

    async fn request_with_body(
        &self,
        effect: Effect,
        body: Option<Vec<u8>>,
        signal: &AbortSignal,
    ) -> Result<(u32, Reply), HostError> {
        if let Some(reason) = signal.reason() {
            return Err(HostError::Aborted(reason));
        }
        let operation = self.issue(effect, body)?;
        let id = operation.id;
        let queue = Rc::downgrade(&self.0);
        let _registration = signal.on_abort(move |reason| {
            if let Some(queue) = queue.upgrade() {
                Self(queue).abort(id, reason);
            }
        });
        poll_fn(|cx| {
            let mut state = self.0.borrow_mut();
            let Some(pending) = state.pending.get_mut(&id) else {
                return Poll::Ready(Err(HostError::Aborted(Value::Null)));
            };
            if let Some(result) = pending.result.take() {
                state.pending.remove(&id);
                return Poll::Ready(result.map(|reply| (id, reply)));
            }
            pending.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    pub(super) fn request_body(&self, id: u32) -> Option<Vec<u8>> {
        self.0.borrow().pending.get(&id)?.request_body.clone()
    }

    pub(super) fn complete(&self, id: u32, result: Response) {
        let waker = {
            let mut state = self.0.borrow_mut();
            let Some(pending) = state.pending.get_mut(&id) else {
                return;
            };
            if pending.result.is_some() {
                return;
            }
            pending.request_body = None;
            pending.result = Some(result);
            pending.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(super) fn fail(&self, id: u32, value: Value) {
        let callback = self.0.borrow().pending.get(&id).is_some_and(|pending| pending.callback);
        let error = if callback {
            HostError::Callback(value)
        } else if value.get("kind").and_then(Value::as_str) == Some("redirect") {
            let reply = Reply::Redirect(
                value
                    .get("status")
                    .and_then(Value::as_u64)
                    .and_then(|status| u16::try_from(status).ok()),
                value.get("requestId").and_then(Value::as_str).map(str::to_owned),
            );
            self.complete(id, Ok(reply));
            return;
        } else {
            HostError::Network(value)
        };
        self.complete(id, Err(error));
    }

    pub(super) fn abort(&self, id: u32, reason: Value) {
        let waker = {
            let mut state = self.0.borrow_mut();
            let Some(pending) = state.pending.get_mut(&id) else {
                return;
            };
            if pending.aborted {
                return;
            }
            pending.aborted = true;
            pending.request_body = None;
            pending.result = Some(Err(HostError::Aborted(reason.clone())));
            let waker = pending.waker.take();
            state.ops.push(Op {
                id,
                effect: Effect::Abort(reason),
            });
            waker
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(super) fn drop_body(&self, id: u32) {
        self.0.borrow_mut().ops.push(Op {
            id,
            effect: Effect::DropBody,
        });
    }

    pub(super) fn drain(&self) -> Vec<Op> {
        std::mem::take(&mut self.0.borrow_mut().ops)
    }

    pub(super) fn clear(&self) {
        let mut state = self.0.borrow_mut();
        state.ops.clear();
        state.pending.clear();
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        let state = self.0.borrow();
        state.pending.is_empty() && state.ops.is_empty()
    }
}

struct Operation {
    id: u32,
    queue: Queue,
}

impl Drop for Operation {
    fn drop(&mut self) {
        let mut state = self.queue.0.borrow_mut();
        if state.pending.remove(&self.id).is_some_and(|pending| !pending.aborted) {
            state.ops.push(Op {
                id: self.id,
                effect: Effect::Abort(Value::Null),
            });
        }
    }
}
