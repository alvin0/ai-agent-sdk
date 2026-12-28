use super::{Effect, EffectKind, EffectPayload, Operation, Running};
use crate::js_glue::host_effects::body;
use crate::js_glue::{Js, JsResult, Type, executor_codec::CompletionKind, promise::Scope};
use std::rc::Rc;

pub(super) enum Reply<V> {
    Head(u32, bool, V),
    Bytes(V),
    Value(V),
}

impl<J: Js> Running<J> {
    // The SDK iterator can hand back the acknowledgement directly. Each
    // value still needs consumer demand, and the batch settles at the last one.
    pub(super) fn direct_emit(&self, op: &Operation<J>) -> JsResult<J, bool> {
        let js = self.js;
        let callback = match op.kind {
            EffectKind::Emit => &self.emit_one,
            EffectKind::EmitBatch => &self.emit_many,
            _ => return Ok(false),
        };
        if let Some(outlet) = &self.outlet {
            if let Some(state) = outlet.receiver.upgrade() {
                self.pending_emits.borrow_mut().insert(op.id);
                op.deliver(js, &state)?;
            }
            return Ok(true);
        }
        if js.is_undefined(callback) {
            return Ok(false);
        }
        self.publish_emit(callback, js.number(f64::from(op.id)), op.value(js)?)?;
        Ok(true)
    }

    pub(super) fn publish_emit(&self, callback: &J::Value, id: J::Value, value: J::Value) -> JsResult<J, ()> {
        let ack = self.ack.borrow().clone();
        if let Some(ack) = ack {
            let effect = self.effect_id(&id)?;
            self.pending_emits.borrow_mut().insert(effect);
            self.js.invoke(callback, &self.options, &[value, ack, id])?;
        }
        Ok(())
    }

    pub(in crate::js_glue) fn acknowledge(&self, id: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let effect = self.effect_id(&id)?;
        if !self.pending_emits.borrow_mut().remove(&effect) {
            return Ok(());
        }
        if self.batches_completions() {
            self.stage_completion(effect, CompletionKind::Unit, js.null());
            self.wake()?;
            return Ok(());
        }
        let result = if js.is_undefined(&self.complete_emit) {
            js.call(&self.task, "completeJson", &[id, js.string("null")])
        } else {
            js.invoke(&self.complete_emit, &self.task, &[id])
        };
        if let Err(error) = result {
            self.failure.replace(Some(error));
        }
        self.wake()?;
        Ok(())
    }

    pub(super) async fn dispatch(
        self: Rc<Self>,
        mut scope: Scope<J>,
        (op, signal): (Operation<J>, J::Value),
        perform: impl AsyncFn(&Rc<Self>, &Scope<J>, &Operation<J>, &J::Value) -> JsResult<J, Reply<J::Value>>,
    ) -> JsResult<J> {
        let js = self.js;
        scope.channel = self.channel.clone();
        let completion = perform(&self, &scope, &op, &signal).await;
        // The executor awaited the effect wrapper separately from the host
        // promise. Preserve that turn so cancellation can win before reply.
        if self.provider.is_none() {
            self.ready.checkpoint(&scope).await?;
        }
        // The controller is private to this operation. Cancellation removes
        // it before aborting. User code receives only its read-only signal.
        let reply = self.complete_effect(&op, completion);
        let active = self.pending.borrow_mut().remove(&op.id).is_some();
        if active {
            self.wake()?;
        }
        reply?;
        Ok(js.undefined())
    }

    fn complete_effect(&self, op: &Operation<J>, result: JsResult<J, Reply<J::Value>>) -> JsResult<J, ()> {
        let js = self.js;
        if self.disposed.get() || !self.pending.borrow().contains_key(&op.id) {
            return Ok(());
        }
        let id = op.id;
        let result = match result {
            Ok(Reply::Head(status, present, headers)) => js.stringify(headers).map(|payload| {
                self.completions.borrow_mut().push(super::Completion {
                    id,
                    kind: CompletionKind::Json,
                    payload,
                    head: Some((status, present)),
                });
            }),
            Ok(Reply::Bytes(bytes)) => self.submit(id, CompletionKind::Bytes, bytes),
            Ok(Reply::Value(value)) if self.batches_completions() && js.nullish(&value) => {
                self.submit(id, CompletionKind::Unit, js.null())
            }
            Ok(Reply::Value(value)) => js
                .stringify(value)
                .and_then(|json| self.submit(id, CompletionKind::Json, json)),
            Err(error) => Err(error),
        };
        if let Err(error) = result
            && !self.disposed.get()
            && self.pending.borrow().contains_key(&op.id)
        {
            let error = js.caught(error)?;
            let json = self.effect_error(op, error)?;
            self.submit(id, CompletionKind::Failure, json)?;
        }
        Ok(())
    }

    fn submit(&self, id: u32, kind: CompletionKind, payload: J::Value) -> JsResult<J, ()> {
        if self.batches_completions() {
            self.stage_completion(id, kind, payload);
        } else {
            let method = match kind {
                CompletionKind::Bytes => "completeBytes",
                CompletionKind::Failure => "fail",
                CompletionKind::Json | CompletionKind::Unit => "completeJson",
            };
            self.js
                .call(&self.task, method, &[self.js.number(f64::from(id)), payload])?;
        }
        Ok(())
    }

    // No controller, promise or JS reply packet for a synchronous Rust step.
    // Never hold a borrow of the task while invoking an observable method.
    pub(super) fn local_provider(&self, op: &Operation<J>) -> JsResult<J, bool> {
        let (Some(port), EffectPayload::Owned(Effect::Call { callback, value }, _)) = (&self.provider, &op.payload)
        else {
            return Ok(false);
        };
        match port.local(callback, value) {
            Ok(None) => return Ok(false),
            Ok(Some(reply)) => {
                if let Some(stream) = self.owned.borrow().as_ref() {
                    stream.task.complete_json(op.id, reply);
                    self.local_reply.set(true);
                }
            }
            Err(error) => {
                let json = self.effect_error(op, self.js.caught(error)?)?;
                self.submit(op.id, CompletionKind::Failure, json)?;
            }
        }
        self.wake()?;
        Ok(true)
    }

    fn effect_error(&self, op: &Operation<J>, error: J::Value) -> JsResult<J> {
        let js = self.js;
        if op.kind == EffectKind::Fetch
            && js.truthy(&js.invoke(&self.redirect, &js.undefined(), std::slice::from_ref(&error))?)
        {
            return js.stringify(js.record(&[("kind", js.string("redirect")), ("status", js.get(&error, "status")?)])?);
        }
        let callback = matches!(op.kind, EffectKind::Call | EffectKind::CallBytes)
            .then(|| op.callback_name(js))
            .transpose()?;
        self.error_json(error, callback.as_ref())
    }

    pub(super) async fn perform(
        self: &Rc<Self>,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J, Reply<J::Value>> {
        let js = self.js;
        match op.kind {
            EffectKind::Fetch => self.fetch(scope, op, signal).await,
            EffectKind::Read | EffectKind::ReadRun => self.read(scope, op, signal).await,
            EffectKind::Sleep => {
                if let Some(port) = &self.provider {
                    port.sleep(scope, op.sleep_ms(js)?, signal).await?;
                    return Ok(Reply::Value(js.null()));
                }
                self.host_sleep(scope, op, signal).await
            }
            EffectKind::Call => self.callback(scope, op, signal).await.map(Reply::Value),
            EffectKind::CallBytes => {
                let callback = op.callback_name(js)?;
                let value = op.callback_value(js)?;
                let payload = if js.is_undefined(&value) { js.null() } else { value };
                let bytes = if let Some((perform, ports)) = &self.wire {
                    crate::js_glue::run_effects::embedding::lease::resume(
                        js,
                        scope,
                        (perform, ports),
                        (callback, payload),
                    )
                    .await?
                } else {
                    let invocation = js.call(&self.host, "call", &[callback, payload, signal.clone()]);
                    scope.wait_result(invocation).await?
                };
                if js.type_of(&bytes) != Type::Null && !js.is_instance(&bytes, &js.global_value("Uint8Array")?)? {
                    return Err(js.error("TypeError", "Expected a byte effect result"));
                }
                Ok(Reply::Bytes(bytes))
            }
            EffectKind::Emit | EffectKind::EmitBatch => {
                self.emit(scope, op, signal).await?;
                Ok(Reply::Value(js.null()))
            }
            EffectKind::Unknown | EffectKind::Abort | EffectKind::DropBody => Ok(Reply::Value(js.null())),
        }
    }

    async fn callback(self: &Rc<Self>, scope: &Scope<J>, op: &Operation<J>, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        if let (Some(port), EffectPayload::Owned(Effect::Call { callback, .. }, _)) = (&self.provider, &op.payload) {
            return port.call(scope, callback, (op.callback_value(js)?, signal)).await;
        }
        if self.lease
            && matches!(&op.payload, EffectPayload::Owned(Effect::Call{callback,..},_) if callback=="batchBoundary")
        {
            // Cached measurements still yield to outstanding provider work.
            self.ready.checkpoint(scope).await?;
            return Ok(js.null());
        }
        if let (Some((job, _)), EffectPayload::Owned(Effect::Call { callback, .. }, _)) = (&self.retry, &op.payload) {
            let result = job.effect(callback, op.callback_value(js)?);
            if !self.lease
                && let Ok(value) = &result
                && matches!(
                    js.type_of(value),
                    Type::Undefined | Type::Null | Type::Boolean | Type::String | Type::Number
                )
            {
                self.ready.checkpoint(scope).await?;
                return result;
            }
            return scope.wait_result(result).await;
        }
        self.host_callback(scope, op, signal).await
    }

    pub(super) async fn host_callback(
        self: &Rc<Self>,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        if let Some((perform, ports)) = &self.wire {
            return crate::js_glue::run_effects::embedding::lease::resume(
                js,
                scope,
                (perform, ports),
                (op.callback_name(js)?, op.callback_value(js)?),
            )
            .await;
        }
        let callback = op.callback_name(js)?;
        let value = op.callback_value(js)?;
        if self.lease {
            let effect = js.call_static(&self.host, "call", &[callback, value, signal.clone()]);
            return scope.wait_result(effect).await;
        }
        let handlers = js.get(&self.options, "errorCallbacks")?;
        let handler = js.opt_call(&handlers, "get", std::slice::from_ref(&callback))?;
        let invoked = if js.truthy(&handler) {
            js.invoke(&handler, &js.undefined(), &[value, signal.clone(), self.resolver()?])
        } else {
            js.call(&self.host, "call", &[callback, value, signal.clone()])
        };
        // A plain scalar cannot be a thenable. dispatch() retains the
        // cancellation checkpoint before committing this synchronous reply.
        match invoked {
            Ok(value)
                if matches!(
                    js.type_of(&value),
                    Type::Undefined | Type::Null | Type::Boolean | Type::String | Type::Number
                ) =>
            {
                self.ready.checkpoint(scope).await?;
                Ok(value)
            }
            result => scope.wait_result(result).await,
        }
    }

    async fn read(
        self: &Rc<Self>,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J, Reply<J::Value>> {
        let js = self.js;
        let (id, max_empty) = op.read_limits(self)?;
        let body = self
            .bodies
            .borrow()
            .get(&id)
            .cloned()
            .ok_or_else(|| js.error("Error", "Rust requested an unknown HTTP body"))?;
        let body = match body {
            body::Body::Host(host) => host,
            body::Body::Stream(body) => {
                let result = match max_empty {
                    Some(max) => body::read_run(js, scope, &body, max).await,
                    None => body::read(js, scope, &body).await,
                };
                self.ready.checkpoint(scope).await?;
                let chunk = result?;
                return Ok(if js.type_of(&chunk) == Type::Number {
                    Reply::Value(chunk)
                } else {
                    Reply::Bytes(chunk)
                });
            }
        };
        let weak = Rc::downgrade(self);
        let abort_signal = signal.clone();
        let (on_abort, listener) = js.scoped_function(move |_| {
            if let Some(running) = weak.upgrade() {
                running.close_body(id, &js.get(&abort_signal, "reason")?)?;
            }
            Ok(js.undefined())
        })?;
        js.listen(signal, &on_abort)?;
        let reading = (|| {
            if let Some(max_empty) = max_empty
                && js.truthy(&js.get(&body, "readRun")?)
            {
                js.call(&body, "readRun", &[max_empty])
            } else {
                js.call(&body, "read", &[])
            }
        })();
        let chunk = scope.wait_result(reading).await;
        js.unlisten(signal, &on_abort)?;
        drop(listener);
        let chunk = chunk?;
        Ok(if js.type_of(&chunk) == Type::Number {
            Reply::Value(chunk)
        } else {
            Reply::Bytes(chunk)
        })
    }

    async fn emit(&self, scope: &Scope<J>, op: &Operation<J>, signal: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if op.kind == EffectKind::Emit {
            let next = js.opt_call(&self.options, "onEmit", &[op.value(js)?, signal.clone()]);
            scope.wait_result(next).await?;
            return Ok(());
        }
        for value in js.elements(&op.value(js)?)? {
            js.call(signal, "throwIfAborted", &[])?;
            let caller = js.get(&self.options, "signal")?;
            if !js.nullish(&caller) {
                js.call(&caller, "throwIfAborted", &[])?;
            }
            let next = js.opt_call(&self.options, "onEmit", &[value, signal.clone()]);
            scope.wait_result(next).await?;
        }
        Ok(())
    }
}
