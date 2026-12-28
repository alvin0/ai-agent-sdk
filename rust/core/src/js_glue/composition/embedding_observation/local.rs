//! One ordered local queue per observer, including batches that settle out of order.
use super::{Js, JsResult, Observer, from_host, timestamp, to_host};
use crate::composition::EmbeddingState;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub(super) type Queue = Rc<RefCell<EmbeddingState>>;
pub(super) fn apply<J: Js>(js: J, queue: &Queue, key: &str, value: J::Value) -> JsResult<J> {
    let input = from_host(js, value)?;
    let result = queue.borrow_mut().apply(key, input);
    to_host(js, &result)
}
impl<J: Js> Observer<J> {
    pub(super) fn queue_span(
        &self,
        name: &str,
        phase: &str,
        (data, correlation): (&J::Value, &J::Value),
    ) -> JsResult<J, bool> {
        let js = self.js;
        let writer = js.get_static(&self.hooks, "localWriter")?;
        if js.is_undefined(&writer) {
            return Ok(false);
        }
        let caps = js.get_static(&self.hooks, "embeddingHooks")?;
        if !crate::js_glue::run_effects::embedding::observation::local_data(js, &caps, data, correlation.clone())? {
            js.call_static(&writer, "release", &[])?;
            return Ok(false);
        }
        let fields = js.array(&[
            self.hook("createOperationId", &[])?,
            js.call_static(&self.scope, "nextSequence", &[])?,
            js.string(name),
            js.string(phase),
            timestamp(js)?,
            self.monotonic()?,
            js.null(),
            correlation.clone(),
            data.clone(),
        ])?;
        let event = crate::observation::local::project(from_host(js, fields)?)
            .ok_or_else(|| js.error("TypeError", "Invalid embedding observation"))?;
        js.call_static(&writer, "reserve", &[])?;
        self.local.borrow_mut().apply("localEvent", event);
        if name == "sdk.embedding.call" && phase == "end" {
            js.call_static(&writer, "release", &[])?;
        }
        Ok(true)
    }

    fn sample(&self, record: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.set_static(record, "time", &self.monotonic()?)?;
        js.set_static(record, "eventDraw", &self.hook("entropyRow", &[js.number(16.)])?)?;
        js.set_static(record, "sequence", &js.call_static(&self.scope, "nextSequence", &[])?)?;
        js.set_static(record, "occurredAt", &timestamp(js)?)?;
        js.set_static(record, "monotonicMs", &self.monotonic()?)
    }
    pub(super) fn local_batch(&self, parent: J::Value, writer: J::Value, facts: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(&writer, "reserve", &[])?;
        let input = js.record_static(&[
            ("parent", js.get_static(&parent, "correlation")?),
            ("facts", facts),
            ("spanDraw", self.hook("entropyRow", &[js.number(8.)])?),
        ])?;
        self.sample(&input)?;
        let started = apply(js, &self.local, "localBatchStart", input)?;
        let slot = js.get_static(&started, "0")?;
        let correlation = js.freeze_object(js.get_static(&started, "1")?)?;
        let context = js.object()?;
        js.spread(&context, parent)?;
        js.set_static(&context, "correlation", &correlation)?;
        js.set_static(&context, "startProviderAttempt", &self.attempt_callback(correlation)?)?;
        let done = Cell::new(false);
        let end = self.bind([slot, writer], move |owner, [slot, writer], [status, error]| {
            if done.replace(true) {
                return Ok(js.undefined());
            }
            js.call_static(&writer, "reserve", &[])?;
            let record = js.record_static(&[("slot", slot)])?;
            owner.sample(&record)?;
            let terminal = js.record_static(&[("status", status)])?;
            if !js.is_undefined(&error) {
                js.define(&terminal, "error", &owner.hook("safeEmbeddingFailure", &[error])?)?;
            }
            js.define(&record, "terminal", &terminal)?;
            let event = apply(js, &owner.local, "localBatchEnd", record)?;
            if js.truthy(&event) {
                js.call_static(&writer, "release", &[])?;
                js.set_static(&event, "resource", &owner.resource)?;
                let frozen = owner.hook("deepFreeze", &[event])?;
                js.call_static(&owner.port, "capture", &[frozen])?;
            }
            Ok(js.undefined())
        })?;
        js.freeze_object(js.record_static(&[("context", js.freeze_object(context)?), ("end", end)])?)
    }
}

// The writer may flush from a synchronous diagnostic read. Keep its JS references
// in the bound receiver so they are collectible with the port.
pub(super) fn install<J: Js>(
    js: J,
    hooks: J::Value,
    (port, resource, supplied): (&J::Value, &J::Value, &J::Value),
    queue: &Queue,
) -> JsResult<J> {
    use crate::js_glue::callback::bind_callback;
    let caps = js.get_static(&hooks, "embeddingHooks")?;
    if js.is_undefined(&caps)
        || !js.nullish(supplied)
        || !js.truthy(&js.call_static(&caps, "inactive", std::slice::from_ref(port))?)
        || js.has(resource, "attributes")?
        || !js.truthy(&js.call_static(&caps, "flatRecord", &[resource.clone(), js.string("reported")])?)
    {
        return Ok(hooks);
    }
    let state = js.record_static(&[
        ("hooks", hooks.clone()),
        ("port", port.clone()),
        ("resource", resource.clone()),
    ])?;
    let pending = queue.clone();
    let send = bind_callback(js, &state, move |[data, _, _]| {
        let resource = js.get_static(&data, "resource")?;
        let packet = apply(js, &pending, "localPacket", resource.clone())?;
        if !js.nullish(&packet)
            && !js.truthy(&js.call_static(
                &js.get_static(&data, "writer")?,
                "publish",
                std::slice::from_ref(&packet),
            )?)
        {
            let events = js.call_static(&js.global_value("JSON")?, "parse", &[packet])?;
            for event in js.elements(&events)? {
                js.set_static(&event, "resource", &resource)?;
                let frozen = js.call_static(&js.get_static(&data, "hooks")?, "deepFreeze", &[event])?;
                js.call_static(&js.get_static(&data, "port")?, "capture", &[frozen])?;
            }
        }
        Ok(js.undefined())
    })?;
    let writer = js.call_static(&caps, "localObservationWriter", &[port.clone(), send])?;
    if js.is_undefined(&writer) {
        return Ok(hooks);
    }
    js.set_static(&state, "writer", &writer)?;
    let result = js.object()?;
    js.spread(&result, hooks)?;
    js.set_static(&result, "localWriter", &writer)?;
    js.set_static(&result, "entropyRow", &js.get_static(&caps, "entropyRow")?)?;
    Ok(result)
}
