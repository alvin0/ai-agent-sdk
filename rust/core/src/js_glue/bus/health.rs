use super::Bus;
use crate::js_glue::{Js, JsResult};
use std::rc::Rc;

impl<J: Js> Bus<J> {
    pub(super) fn health(&self) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[
            ("closed", js.boolean(self.closed.get())),
            ("events", js.get(&self.queue, "size")?),
            ("bytes", js.get(&self.queue, "bytes")?),
            ("counters", self.counters.clone()),
        ])?;
        self.hook("deepFreeze", &[self.policy("busHealth", state)?])
    }

    pub(super) fn notify_health(self: &Rc<Self>) {
        let _ = self.notify();
    }

    fn notify(self: &Rc<Self>) -> JsResult<J> {
        let js = self.js;
        let callback = self.option("onHealthChange")?;
        if js.is_undefined(&callback) {
            return Ok(js.undefined());
        }
        let bus = Rc::clone(self);
        let invoke = js.function(move |_| js.invoke(&callback, &js.undefined(), &[bus.health()?]))?;
        self.sync_effect("health", invoke)
    }

    pub(super) fn open_span(self: &Rc<Self>, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let backend = self.option("openSpan")?;
        if js.is_undefined(&backend) {
            return self.hook("createCoreSpan", &[input]);
        }
        let span_input = input.clone();
        let captured = || {
            let invoke =
                js.function(move |_| js.invoke(&backend, &js.undefined(), std::slice::from_ref(&span_input)))?;
            self.hook("snapshotObservationSpan", &[self.sync_effect("openSpan", invoke)?])
        };
        let failed = |key, error, message| {
            self.increment("processorFailures")?;
            self.record_failure((key, message), &error, false)
        };
        let result = match captured() {
            Ok(span) if !js.is_undefined(&span) => return Ok(span),
            Ok(_) => failed(
                "span:invalid",
                js.new_instance("TypeError", &[js.string("invalid span")])?,
                "observation span backend returned an invalid span",
            ),
            Err(error) => failed("span:throw", js.caught(error)?, "observation span backend failed"),
        };
        result?;
        self.hook("createCoreSpan", &[input])
    }

    pub(super) fn set_failure(&self, error: &J::Value, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        let error = self.hook("safeFailure", &[error.clone(), js.string(message)])?;
        js.set(&self.counters, "lastFailure", &error)
    }

    pub(super) fn record_exporter_failure(
        self: &Rc<Self>,
        registration: &J::Value,
        error: &J::Value,
        emit: bool,
    ) -> JsResult<J, ()> {
        let js = self.js;
        self.increment("exporterFailures")?;
        if self.is(&js.get(registration, "requirement")?, "required") {
            js.set(&self.counters, "requiredFailure", &js.boolean(true))?;
        }
        self.set_failure(error, "observation exporter failed")?;
        self.notify_health();
        if emit {
            let id = js.get(&js.get(registration, "exporter")?, "id")?;
            let id = js.global_call("String", &[id])?;
            let key = format!("exporter:{}", js.text(&id).unwrap_or_default());
            self.record_failure((&key, "observation exporter failed"), error, true)?;
        }
        Ok(())
    }

    pub(super) fn record_failure(
        self: &Rc<Self>,
        (key, message): (&str, &str),
        error: &J::Value,
        emit: bool,
    ) -> JsResult<J, ()> {
        self.set_failure(error, message)?;
        self.notify_health();
        if !emit || self.closing.get() || self.closed.get() || !self.protected_failures.borrow_mut().insert(key.into())
        {
            return Ok(());
        }
        let _ = self.publish_failure(key);
        Ok(())
    }

    fn publish_failure(self: &Rc<Self>, key: &str) -> JsResult<J, ()> {
        let js = self.js;
        let error = js.object()?;
        js.spread(&error, js.get(&self.counters, "lastFailure")?)?;
        let event = js.record(&[
            ("schemaVersion", js.number(1.0)),
            ("eventId", self.hook("createOperationId", &[])?),
            ("sequence", js.call(&self.scope, "nextSequence", &[])?),
            ("name", js.string("sdk.observer.failure")),
            ("phase", js.string("point")),
            ("occurredAt", self.hook("observationTimestamp", &[])?),
            ("monotonicMs", js.call(&self.scope, "monotonicMs", &[])?),
            ("priority", js.string("critical")),
            ("resource", self.resource.clone()),
            ("correlation", self.correlation.clone()),
            (
                "data",
                js.record(&[
                    ("observerId", js.string(key)),
                    ("failureKind", js.string("contained")),
                    ("count", js.number(1.0)),
                    ("error", error),
                ])?,
            ),
        ])?;
        self.enqueue_event(self.prepare_event(event, true)?, true)?;
        Ok(())
    }
}
