use super::Bus;
use crate::{
    js_glue::{
        Js, JsResult,
        promise::{Deferred, Scope, promise, settle},
        run_task,
    },
    observability::checkpoint_receipt,
};
use std::{cell::RefCell, rc::Rc};

impl<J: Js> Bus<J> {
    pub(super) async fn checkpoint(self: Rc<Self>, scope: Scope<J>, event: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let receipt = self.capture(event)?;
        if !self.is(&js.get(&receipt, "status")?, "accepted") || self.is(&self.mode, "operational") {
            return Ok(receipt);
        }
        let id = js.get(&receipt, "eventId")?;
        let targets = js.call(&self.queue, "checkpoint", std::slice::from_ref(&id))?;
        let complete = if js.is_undefined(&targets) {
            false
        } else {
            let pending = self.schedule(targets, self.option("flushTimeoutMs")?, signal);
            let outcome = scope.wait_result(pending).await?;
            js.truthy(&js.get(&outcome, "requiredComplete")?)
        };
        let boundary = complete
            .then(|| self.hook("requiredBoundary", std::slice::from_ref(&self.registrations())))
            .transpose()?;
        let boundary = boundary.as_ref().and_then(|value| js.text(value));
        let receipt = checkpoint_receipt(&js.text(&id).unwrap_or_default(), boundary.as_deref());
        js.parse(js.string(&receipt.to_string()))
            .and_then(|receipt| self.freeze(receipt))
    }

    pub(super) fn flush(self: &Rc<Self>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.closed.get() || self.closing.get() {
            return Err(js.error("TypeError", "observability is closed"));
        }
        let targets = js.call(&self.queue, "ids", &[])?;
        let pending = self.schedule(targets, self.option("flushTimeoutMs")?, signal)?;
        js.call(&pending, "then", &[js.get(&self.hooks, "publicFlushResult")?])
    }

    fn schedule(self: &Rc<Self>, targets: J::Value, timeout: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let Deferred {
            promise: result,
            resolve,
            reject,
        } = Deferred::new(js)?;
        self.foreground.set(self.foreground.get().saturating_add(1));
        let bus = Rc::clone(self);
        let task = js.function(move |_| {
            bus.foreground.set(bus.foreground.get().saturating_sub(1));
            let result = js
                .record(&[("external", signal.clone())])
                .and_then(|control| bus.flush_internal(targets.clone(), timeout.clone(), control));
            let resolve = resolve.clone();
            let reject = reject.clone();
            promise(js, |scope| async move {
                settle(js, &resolve, &reject, scope.wait_result(result).await);
                Ok(js.undefined())
            })
        })?;
        self.queue_flush(task)?;
        Ok(result)
    }

    fn queue_flush(&self, task: J::Value) -> JsResult<J, ()> {
        let previous = self.tail.borrow().clone();
        let pending = self.js.call(&previous, "then", &[task.clone(), task])?;
        self.tail.replace(pending);
        Ok(())
    }

    fn flush_internal(self: &Rc<Self>, targets: J::Value, timeout: J::Value, control: J::Value) -> JsResult<J> {
        let js = self.js;
        let bus = Rc::clone(self);
        let remove = js.function(move |[entry, exported, _]| {
            bus.remove_entry(entry, js.truthy(&exported))?;
            Ok(js.undefined())
        })?;
        let bus = Rc::clone(self);
        let failure = js.function(move |[registration, error, _]| {
            bus.record_exporter_failure(&registration, &error, true)?;
            Ok(js.undefined())
        })?;
        let bus = Rc::clone(self);
        let notify = js.function(move |_| {
            bus.notify_health();
            Ok(js.undefined())
        })?;
        let bus = Rc::clone(self);
        let pressure = js.function(move |_| bus.pressure())?;
        let resources = js.record(&[
            ("queue", self.queue.clone()),
            ("registrations", self.registrations()),
            ("counters", self.counters.clone()),
            ("removeEntry", remove),
            ("recordExporterFailure", failure),
            ("notifyHealth", notify),
            ("pacing", self.pacing.clone()),
            ("underPressure", pressure),
        ])?;
        self.hook("flushBus", &[resources, targets, timeout, control])
    }

    fn pressure(&self) -> JsResult<J> {
        let js = self.js;
        let policy = js.get(&self.hooks, "DRAIN_POLICY")?;
        js.call(&self.queue, "holds", &[js.get(&policy, "shedPressure")?])
    }

    pub(super) fn create_drain(self: &Rc<Self>, now: J::Value) -> JsResult<J> {
        let js = self.js;
        let ops = js.object()?;
        for name in [
            "canDrain",
            "hasBacklog",
            "stepTargets",
            "flush",
            "foregroundWaiting",
            "enqueue",
            "resumeAt",
        ] {
            let bus = Rc::downgrade(self);
            let call = js.function(move |[first, second, _]| match bus.upgrade() {
                Some(bus) => bus.drain_effect(name, first, second),
                None => Ok(js.undefined()),
            })?;
            js.set(&ops, name, &call)?;
        }
        js.construct(&js.get(&self.hooks, "BackgroundDrain")?, &[ops, now])
    }

    fn drain_effect(self: &Rc<Self>, name: &str, first: J::Value, second: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "canDrain" => Ok(js.boolean(
                js.truthy(&js.get(&self.registrations(), "length")?) && !self.closing.get() && !self.closed.get(),
            )),
            "hasBacklog" => self.has_backlog(js.truthy(&first)),
            "stepTargets" => self.step_targets(),
            "flush" => {
                let pending = self.flush_internal(
                    first,
                    self.option("flushTimeoutMs")?,
                    js.record(&[("background", js.boolean(true)), ("yieldBeforeBatch", second)])?,
                )?;
                let step = js.function(move |[outcome, _, _]| js.get(&outcome, "step"))?;
                js.call(&pending, "then", &[step])
            }
            "foregroundWaiting" => Ok(js.boolean(self.foreground.get() > 0)),
            "enqueue" => {
                self.queue_flush(first)?;
                Ok(js.undefined())
            }
            "resumeAt" => self.hook(
                "pausedResumeAt",
                &[self.registrations(), self.pacing.clone(), self.queue.clone()],
            ),
            _ => Err(self.invalid_effect(name)),
        }
    }

    fn step_exporters(&self) -> JsResult<J> {
        self.hook(
            "stepExporterIds",
            &[self.registrations(), self.pacing.clone(), self.pressure()?],
        )
    }

    fn has_backlog(&self, force: bool) -> JsResult<J> {
        let js = self.js;
        let read = |value: &J::Value, key: &str| js.get(value, key).map(|value| js.numeric(&value).unwrap_or_default());
        let max_events = || {
            self.option("maxBatchEvents")
                .map(|value| js.numeric(&value).unwrap_or_default())
        };
        let max_bytes = || {
            self.option("maxBatchBytes")
                .map(|value| js.numeric(&value).unwrap_or_default())
        };
        for id in js.elements(&self.step_exporters()?)? {
            let backlog = js.call(&self.queue, "backlog", &[id])?;
            let events = read(&backlog, "events")?;
            let ready = if force {
                events > 0.0
            } else {
                events >= max_events()? || read(&backlog, "bytes")? >= max_bytes()?
            };
            if ready {
                return Ok(js.boolean(true));
            }
        }
        Ok(js.boolean(false))
    }

    fn step_targets(&self) -> JsResult<J> {
        let js = self.js;
        let size = js.numeric(&self.option("maxBatchEvents")?).unwrap_or_default();
        let policy = js.get(&self.hooks, "DRAIN_POLICY")?;
        let steps = js.numeric(&js.get(&policy, "batchesPerStep")?).unwrap_or_default();
        let exporters = js.new_instance("Set", &[self.step_exporters()?])?;
        let ids = js.call(&self.queue, "stepIds", &[js.number(size * steps), exporters])?;
        if js.truthy(&js.get(&ids, "size")?) {
            Ok(ids)
        } else {
            Ok(js.undefined())
        }
    }

    pub(super) fn shutdown(self: &Rc<Self>, signal: J::Value) -> JsResult<J> {
        if let Some(pending) = self.shutdown.borrow().clone() {
            return Ok(pending);
        }
        let js = self.js;
        self.closing.set(true);
        self.drain("stop")?;
        let targets = js.call(&self.queue, "ids", &[])?;
        let pending = promise(js, |scope| Rc::clone(self).close(scope, targets, signal))?;
        self.shutdown.replace(Some(pending.clone()));
        Ok(pending)
    }

    async fn close(self: Rc<Self>, scope: Scope<J>, targets: J::Value, signal: J::Value) -> JsResult<J> {
        let deadline = self.hook("deadlineSignal", &[self.option("shutdownTimeoutMs")?, signal])?;
        let closed = self.close_exporters(&scope, targets, &deadline).await;
        self.js.call(&deadline, "clear", &[])?;
        self.closed.set(true);
        self.registrations.replace(self.js.array(&[])?);
        self.js.call(&self.queue, "close", &[])?;
        self.notify_health();
        closed
    }

    async fn close_exporters(self: &Rc<Self>, scope: &Scope<J>, targets: J::Value, deadline: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = js.get(deadline, "signal")?;
        let mut lifetime = crate::js_glue::callback::CallbackScope::new(js);
        let callbacks = self.close_callbacks(targets, &signal, &mut lifetime)?;
        let options = js.record(&[("errorCallbacks", callbacks.errors)])?;
        let host = js.record(&[("call", callbacks.call)])?;
        let length = js.get(&self.registrations(), "length")?;
        let task = self.hook("observationTask", &[js.string("shutdown"), js.stringify(length)?])?;
        let args = js.array(&[task, host, options])?;
        let result = scope.wait_result(run_task(js, args)).await?;
        self.freeze(result)
    }

    fn close_callbacks(
        self: &Rc<Self>,
        targets: J::Value,
        signal: &J::Value,
        lifetime: &mut crate::js_glue::callback::CallbackScope<J>,
    ) -> JsResult<J, CloseCallbacks<J>> {
        let js = self.js;
        let state = Rc::new(Closing {
            targets,
            signal: signal.clone(),
            registration: RefCell::new(js.undefined()),
            close: RefCell::new(js.undefined()),
        });
        let bus = Rc::clone(self);
        let effects = Rc::clone(&state);
        let call = lifetime
            .function(move |[name, input, _]| bus.close_effect(&effects, &js.text(&name).unwrap_or_default(), input))?;
        let bus = Rc::clone(self);
        let failure = lifetime.function(move |[error, _, resolve]| {
            let registration = state.registration.borrow().clone();
            let error = js.invoke(&resolve, &js.undefined(), &[error])?;
            bus.record_exporter_failure(&registration, &error, false)?;
            Ok(js.undefined())
        })?;
        let errors = js.new_instance("Map", &[])?;
        js.call(&errors, "set", &[js.string("recordShutdownFailure"), failure])?;
        Ok(CloseCallbacks { call, errors })
    }

    fn close_effect(self: &Rc<Self>, state: &Closing<J>, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "flush" => {
                let pending = self.schedule(
                    state.targets.clone(),
                    self.option("shutdownTimeoutMs")?,
                    state.signal.clone(),
                )?;
                js.call(&pending, "then", &[js.get(&self.hooks, "publicFlushResult")?])
            }
            "selectShutdown" => {
                let registration = self.indexed(&self.registrations(), input)?;
                state.registration.replace(registration.clone());
                let exporter = js.get(&registration, "exporter")?;
                let close = js.get(&exporter, "shutdown")?;
                let bound = if js.nullish(&close) {
                    js.undefined()
                } else {
                    js.call(
                        &close,
                        "bind",
                        &[js.get(&registration, "exporter")?, state.signal.clone()],
                    )?
                };
                state.close.replace(bound);
                Ok(js.boolean(!js.is_undefined(&close)))
            }
            "shutdownExporter" => {
                let close = state.close.borrow().clone();
                let result = js.invoke(&close, &js.undefined(), &[])?;
                let pending = js.call(&js.global_value("Promise")?, "resolve", &[result])?;
                self.hook("raceAbort", &[pending, state.signal.clone()])
            }
            _ => Err(self.invalid_effect(name)),
        }
    }
}

struct CloseCallbacks<J: Js> {
    call: J::Value,
    errors: J::Value,
}

struct Closing<J: Js> {
    targets: J::Value,
    signal: J::Value,
    registration: RefCell<J::Value>,
    close: RefCell<J::Value>,
}
