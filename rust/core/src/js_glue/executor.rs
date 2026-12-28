mod dispatch;
mod effects;
mod errors;
mod fetch;
mod owned;
mod setup;
mod stream;
pub(super) use setup::{prepare, prepare_provider};

use super::{
    Js, JsResult,
    executor_codec::{CompletionKind, effect_id},
    promise::{CompletionBatch, Scope, promise},
};
use crate::io::bridge::{BridgeTask, Effect};
use errors::has;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
};

enum Pending<V> {
    Effect(V),
    Read(u32),
    Lease,
}

pub(super) struct Running<J: Js> {
    js: J,
    task: J::Value,
    lease: bool,
    wire: Option<(J::Value, J::Value)>,
    retry: Option<(super::composition::RetryJob<J>, J::Value)>,
    channel: Option<Rc<super::promise::Channel<J>>>,
    owned: Rc<RefCell<Option<crate::provider_http::stream::Stream>>>,
    provider: Option<super::provider::Operation<J>>,
    outlet: Option<setup::Outlet<J>>,
    host: J::Value,
    http: Option<(J::Value, J::Value)>,
    options: J::Value,
    redirect: J::Value,
    emit_one: J::Value,
    emit_many: J::Value,
    poll_direct: J::Value,
    complete_emit: J::Value,
    advance: Option<J::Value>,
    advance_one: Option<J::Value>,
    completions: RefCell<Vec<Completion<J>>>,
    ack: RefCell<Option<J::Value>>,
    pending: RefCell<HashMap<u32, Pending<J::Value>>>,
    pending_emits: RefCell<HashSet<u32>>,
    bodies: RefCell<HashMap<u32, super::host_effects::body::Body<J::Value>>>,
    errors: RefCell<HashMap<u32, J::Value>>,
    ready: CompletionBatch<J>,
    local_reply: Cell<bool>,
    failure: RefCell<Option<J::Error>>,
    disposed: Cell<bool>,
}

/// Retry effects already have a Rust task and a fixed callback set. Keep
/// their channel here instead of exporting a JS Map of bound Rust functions.
pub(super) fn run_retry<J: Js>(
    js: J,
    task: BridgeTask,
    (host, signal): (J::Value, J::Value),
    job: super::composition::RetryJob<J>,
) -> JsResult<J> {
    let mut running = setup::owned(js, task)?;
    running.retry = Some((job, signal));
    running.host = host;
    let running = Rc::new(running);
    promise(js, |scope| running.run(scope))
}

pub fn run_task<J: Js>(js: J, args: J::Value) -> JsResult<J> {
    start_task(js, args, None)
}

pub fn run_owned_task<J: Js>(js: J, args: J::Value, owned: BridgeTask) -> JsResult<J> {
    start_task(js, args, Some(owned))
}

fn start_task<J: Js>(js: J, args: J::Value, owned: Option<BridgeTask>) -> JsResult<J> {
    let running = prepare(js, args, owned)?;
    promise(js, |scope| running.run(scope))
}

impl<J: Js> Running<J> {
    fn initialize_ack(self: &Rc<Self>) -> JsResult<J, ()> {
        let js = self.js;
        if js.is_undefined(&self.emit_one) && js.is_undefined(&self.emit_many) {
            return Ok(());
        }
        let weak = Rc::downgrade(self);
        let ack = js.function(move |[id, _, _]| {
            if let Some(state) = weak.upgrade() {
                state.acknowledge(id)?;
            }
            Ok(js.undefined())
        })?;
        self.ack.replace(Some(ack));
        Ok(())
    }

    pub(super) async fn run(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.js;
        if let Some(outlet) = &self.outlet {
            let result = self.drive(&scope, &js.undefined()).await;
            self.disposed.set(true);
            self.errors.borrow_mut().clear();
            let reason = outlet.signal.borrow().clone().unwrap_or_else(|| js.undefined());
            self.dispose(reason)?;
            return result;
        }
        let signal = match &self.retry {
            Some((_, signal)) => signal.clone(),
            None => js.get(&self.options, "signal")?,
        };
        let weak = Rc::downgrade(&self);
        let (wake, listener) = js.scoped_function(move |_| {
            if let Some(running) = weak.upgrade() {
                running.wake()?;
            }
            Ok(js.undefined())
        })?;
        js.listen(&signal, &wake)?;
        let result = self.drive(&scope, &signal).await;
        // A callback can resolve the same handle more than once, and one abort
        // reason can fan out to several effects. Release the table after final
        // decoding, before invoking any host cleanup.
        self.disposed.set(true);
        self.errors.borrow_mut().clear();
        let unlisten = js.unlisten(&signal, &wake);
        drop(listener);
        let reason = js.opt_get(&signal, "reason");
        let dispose = self.dispose(reason.as_ref().cloned().unwrap_or_else(|_| js.undefined()));
        unlisten?;
        reason?;
        dispose?;
        result
    }

    async fn signal_cancellation(&self, scope: &Scope<J>, signal: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let reason = match &self.outlet {
            Some(outlet) => outlet.signal.borrow().clone().unwrap_or_else(|| js.undefined()),
            None => js.get(signal, "reason")?,
        };
        // Fetch sees cancellation synchronously. Reader teardown follows the pending read reaction.
        if self.reading_body() {
            scope.wait_result(Ok(js.undefined())).await?;
        }
        self.abort_task(self.error_json(reason, None)?)
    }

    async fn drive(self: &Rc<Self>, scope: &Scope<J>, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut signalled = false;
        loop {
            self.ready.reset();
            let aborted = self.aborted(signal)?;
            if aborted && !signalled {
                signalled = true;
                self.signal_cancellation(scope, signal).await?;
            }
            if let Some(done) = self.poll_step()? {
                return self.finish_step(scope, done).await;
            }
            if aborted && !self.settle_after_abort()? {
                return Err(js.throw(js.get(signal, "reason")?));
            }
            if let Some(error) = self.failure.take() {
                return Err(error);
            }
            // A successful private HTTP transition has already completed
            // the owned task. Recheck abort and failure on the next poll.
            // Keep the checkpoint if racing a timer or an outstanding read.
            if self.local_reply.take() && self.pending.borrow().is_empty() && self.pending_emits.borrow().is_empty() {
                continue;
            }
            self.ready.wait(scope).await?;
        }
    }

    async fn finish_step(self: &Rc<Self>, scope: &Scope<J>, done: J::Value) -> JsResult<J> {
        if self.outlet.is_some() {
            return Ok(done);
        }
        scope.wait_result(self.complete(done)).await
    }

    fn poll_step(self: &Rc<Self>) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if !J::CALLBACK_TASKS_ONLY && self.owned.borrow().is_some() {
            return self.poll_owned();
        }
        let compact =
            !js.is_undefined(&self.emit_one) && (self.advance.is_some() || !js.is_undefined(&self.poll_direct));
        let step = if let Some(advance) = &self.advance {
            self.advance_step(advance, compact)?
        } else if compact {
            js.invoke(&self.poll_direct, &self.task, &[])?
        } else {
            js.parse(js.call(&self.task, "poll", &[])?)?
        };
        if compact && js.is_array(&step)? {
            if self.can_dispatch()? {
                let id = js.get(&step, "0")?;
                self.publish_emit(&self.emit_one, id, js.get(&step, "1")?)?;
            }
            return Ok(None);
        }
        let done = js.get(&step, "done")?;
        self.dispatch_step(js.get(&step, "ops")?, js.truthy(&done))?;
        Ok(js.truthy(&done).then_some(done))
    }

    fn advance_step(&self, advance: &J::Value, compact: bool) -> JsResult<J> {
        let js = self.js;
        let replies = self.completions.take();
        let mode = js.boolean(compact);
        let result = match (&self.advance_one, replies.as_slice()) {
            (Some(single), [completion]) => {
                let header = js.number(completion.kind.header(completion.id, compact));
                js.invoke(single, &self.task, &[header, completion.payload.clone()])?
            }
            (_, []) => js.invoke(advance, &self.task, &[js.null(), mode])?,
            (_, replies) => {
                let batch = replies
                    .iter()
                    .flat_map(|reply| {
                        [
                            js.number(f64::from(reply.id)),
                            reply.kind.encode(js),
                            reply.payload.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();
                js.invoke(advance, &self.task, &[js.array(&batch)?, mode])?
            }
        };
        js.parse(result)
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if let Some(outlet) = &self.outlet {
            return Ok(outlet.signal.borrow().is_some());
        }
        Ok(js.equal(&js.opt_get(signal, "aborted")?, &js.boolean(true)))
    }

    fn settle_after_abort(&self) -> JsResult<J, bool> {
        Ok(self.retry.is_some()
            || self.outlet.is_some()
            || self.js.truthy(&self.js.get(&self.options, "settleAfterAbort")?))
    }

    fn close_body(&self, id: u32, reason: &J::Value) -> JsResult<J, ()> {
        let body = self.bodies.borrow_mut().remove(&id);
        use super::host_effects::body::{self, Body};
        match body {
            Some(Body::Stream(reader)) => {
                body::cancel(self.js, &reader, reason.clone())?;
            }
            Some(Body::Host(body)) => {
                self.js.call(&body, "cancel", std::slice::from_ref(reason))?;
            }
            None => {}
        }
        Ok(())
    }

    fn cancel_all(&self, reason: &J::Value) -> JsResult<J, ()> {
        for controller in self.pending.take().into_values() {
            if let Pending::Effect(controller) = controller {
                self.js.call(&controller, "abort", std::slice::from_ref(reason))?;
            }
        }
        let ids = self.bodies.borrow().keys().copied().collect::<Vec<_>>();
        for id in ids {
            self.close_body(id, reason)?;
        }
        Ok(())
    }

    fn dispose(&self, reason: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let result = self.cancel_all(&reason);
        self.pending_emits.borrow_mut().clear();
        if self.owned.take().is_none() {
            js.call(&self.task, "free", &[])?;
        }
        result
    }

    fn complete(self: &Rc<Self>, done: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.retry.is_some() {
            return Ok(done);
        }
        if js.has(&done, "Err")? {
            let error = js.get(&done, "Err")?;
            let embedding = js.get(&self.options, "rehydrateEmbeddingError")?;
            let error = if js.truthy(&embedding) && has(js, &error, "embeddingFault")? {
                js.invoke(&embedding, &self.options, &[error])?
            } else {
                self.original(error)?
            };
            return Err(js.throw(error));
        }
        let value = js.get(&done, "Ok")?;
        let decode = js.get(&self.options, "decodeResult")?;
        if js.truthy(&decode) {
            js.invoke(&decode, &self.options, &[value, self.resolver()?])
        } else {
            Ok(value)
        }
    }

    pub(super) fn wake(&self) -> JsResult<J, ()> {
        self.ready.notify()
    }

    fn id(&self, op: &J::Value, field: &str) -> JsResult<J, u32> {
        let js = self.js;
        self.effect_id(&js.get(op, field)?)
    }

    fn effect_id(&self, value: &J::Value) -> JsResult<J, u32> {
        effect_id(self.js, value)
    }

    fn stage_completion(&self, id: u32, kind: CompletionKind, payload: J::Value) {
        self.completions.borrow_mut().push(Completion {
            id,
            kind,
            payload,
            head: None,
        });
    }
}

struct Completion<J: Js> {
    head: Option<(u32, bool)>,
    id: u32,
    kind: CompletionKind,
    payload: J::Value,
}

struct Operation<J: Js> {
    id: u32,
    kind: EffectKind,
    payload: EffectPayload<J>,
}

enum EffectPayload<J: Js> {
    Owned(Effect, bool),
    Legacy(J::Value),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EffectKind {
    Abort,
    DropBody,
    Fetch,
    Read,
    ReadRun,
    Sleep,
    Call,
    CallBytes,
    Emit,
    EmitBatch,
    Unknown,
}

impl EffectKind {
    fn from_code(value: Option<&str>) -> Self {
        match value {
            Some("abort") => Self::Abort,
            Some("dropBody") => Self::DropBody,
            Some("fetch") => Self::Fetch,
            Some("read") => Self::Read,
            Some("readRun") => Self::ReadRun,
            Some("sleep") => Self::Sleep,
            Some("call") => Self::Call,
            Some("callBytes") => Self::CallBytes,
            Some("emit") => Self::Emit,
            Some("emitBatch") => Self::EmitBatch,
            Some(_) | None => Self::Unknown,
        }
    }
}
