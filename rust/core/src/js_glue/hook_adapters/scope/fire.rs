use super::{Driver, Js, JsResult, overlay, values};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

impl<J: Js> Driver<J> {
    pub(super) fn fire(&self, args: [J::Value; 4]) -> JsResult<J> {
        let driver = self.clone();
        promise(self.hooks.js, |job| async move { driver.fire_async(&job, args).await })
    }

    async fn fire_async(&self, job: &Scope<J>, [event, payload, signal, position]: [J::Value; 4]) -> JsResult<J> {
        let js = self.hooks.js;
        let signal = if js.is_undefined(&signal) {
            self.get("signal")?
        } else {
            signal
        };
        let position = if js.is_undefined(&position) {
            self.get("position")?
        } else {
            position
        };
        if js.equal(&event, &js.string("SubagentStart")) {
            js.set_static(&self.state, "workerStarted", &js.boolean(true))?;
        }
        let registrations = js.invoke(
            &self.get("registrations")?,
            &js.undefined(),
            std::slice::from_ref(&event),
        )?;
        let state = js.record_static(&[
            ("event", event.clone()),
            ("payload", payload),
            ("signal", signal),
            ("at", position),
            ("registrations", registrations),
            ("slots", js.array(&[])?),
            ("opaque", js.array(&[])?),
        ])?;
        let effects = self.hooks.effects(
            (self.clone(), state.clone()),
            &[
                "select",
                "copyInput",
                "copyFailure",
                "invoke",
                "same",
                "finalize",
                "publish",
                "stop",
            ],
            |_, (driver, state), name, raw| driver.effect(&state, name, raw),
        )?;
        let input = js.record_static(&[("event", event)])?;
        let result = job.wait_result(self.hooks.task("hookFire", input, effects)).await?;
        let object = js.global_value("Object")?;
        let opaque = js.get_static(&state, "opaque")?;
        for field in ["updatedArgs", "updatedResult"] {
            if js.truthy(&js.call_static(&object, "hasOwn", &[result.clone(), js.string(field)])?) {
                js.set(
                    &result,
                    field,
                    &super::super::at(js, &opaque, &js.get(&result, field)?)?,
                )?;
            }
        }
        Ok(result)
    }

    fn effect(&self, state: &J::Value, name: &str, raw: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        match name {
            "select" => self.select(state),
            "copyInput" => self.copy_input(state, raw),
            "copyFailure" => {
                let error = js.new_instance("Error", &[raw])?;
                let event = js.get_static(state, "event")?;
                self.end(self.start(event.clone())?, js.string("error"), error.clone())?;
                self.log(event, error)
            }
            "invoke" => self.invoke_slot(state, &raw),
            "same" => self.same(state, &raw),
            "finalize" => self.finalize(state, &raw),
            "publish" => self.publish(js.get_static(state, "event")?, &raw, js.get_static(state, "at")?),
            _ => {
                if js.nullish(&self.get("stopReason")?) {
                    js.set_static(&self.state, "stopReason", &raw)?;
                }
                Ok(js.undefined())
            }
        }
    }

    fn select(&self, state: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let hooks = self.hooks.clone();
        let event = js.get_static(state, "event")?;
        let payload = js.get_static(state, "payload")?;
        let select = js.function(move |[registration, index, _]| {
            let matcher = js.get_static(&registration, "matcher")?;
            if js.truthy(&values::matches(&hooks, event.clone(), payload.clone(), matcher)?) {
                return js
                    .array(&[js.record_static(&[("index", index), ("name", js.get_static(&registration, "id")?)])?]);
            }
            js.array(&[])
        })?;
        js.call_static(&js.get_static(state, "registrations")?, "flatMap", &[select])
    }

    fn identity(&self, state: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let output = overlay(js, self.get("identity")?, &[])?;
        js.spread(&output, js.get_static(state, "at")?)?;
        Ok(output)
    }

    fn copy_input(&self, state: &J::Value, count: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let fields = self.identity(state)?;
        js.spread(&fields, js.get_static(state, "payload")?)?;
        js.set_static(&fields, "hookEventName", &js.get_static(state, "event")?)?;
        let snapshot = js.global_call("structuredClone", &[fields])?;
        let clone = bind_callback(js, &snapshot, move |[snapshot, _, index]| {
            if js.equal(&index, &js.number(0.0)) {
                Ok(snapshot)
            } else {
                js.global_call("structuredClone", &[snapshot])
            }
        })?;
        let inputs = js.call_static(
            &js.global_value("Array")?,
            "from",
            &[js.record_static(&[("length", count)])?, clone],
        )?;
        js.set_static(state, "inputs", &inputs)?;
        Ok(js.undefined())
    }

    fn invoke_slot(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let event = js.get_static(state, "event")?;
        let name = js.get_static(raw, "name")?;
        let signal = js.get_static(state, "signal")?;
        let registration = super::super::at(
            js,
            &js.get_static(state, "registrations")?,
            &js.get_static(raw, "index")?,
        )?;
        let parent =
            if js.truthy(&js.get_static(&registration, "async")?) && !js.truthy(&js.get_static(&signal, "aborted")?) {
                js.combine_abort_signals(&[
                    self.get("signal")?,
                    js.get_static(&self.inbox("controller")?, "signal")?,
                ])?
            } else {
                signal
            };
        let input = super::super::at(js, &js.get_static(state, "inputs")?, &js.get_static(raw, "position")?)?;
        let policy = js.record_static(&[("event", event.clone()), ("name", name.clone()), ("parent", parent)])?;
        let pending = self.invoke(registration.clone(), input, policy)?;
        if js.truthy(&js.get_static(&registration, "async")?) {
            self.queue(state, pending, (event, name))
        } else {
            self.slot_result(state, pending, (name, registration))
        }
    }

    fn queue(&self, state: &J::Value, pending: J::Value, (event, name): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.hooks.js;
        let entry = js.record_static(&[("event", event), ("name", name), ("position", self.identity(state)?)])?;
        js.call_static(&self.inbox("pending")?, "push", std::slice::from_ref(&entry))?;
        let delivered = bind_callback(js, &entry, move |[entry, value, _]| {
            js.set_static(&entry, "result", &value)?;
            Ok(js.undefined())
        })?;
        let dropped = bind_callback(js, &entry, move |[entry, _, _]| {
            js.set_static(&entry, "result", &js.null())?;
            Ok(js.undefined())
        })?;
        js.call_static(&pending, "then", &[delivered, dropped])?;
        Ok(js.null())
    }

    fn slot_result(
        &self,
        state: &J::Value,
        pending: J::Value,
        (name, registration): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let data = js.record_static(&[("state", state.clone()), ("name", name), ("registration", registration)])?;
        let callback = bind_callback(js, &data, move |[data, result, _]| project(js, &data, &result))?;
        js.call_static(&pending, "then", &[callback])
    }

    fn same(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let left = js.get_static(raw, "1")?;
        let right = js.get_static(raw, "2")?;
        if js.equal(&js.get_static(raw, "0")?, &js.string("updatedPrompt")) {
            return js.call_static(&js.global_value("Object")?, "is", &[left, right]);
        }
        let opaque = js.get_static(state, "opaque")?;
        Ok(js.boolean(values::same(
            js,
            super::super::at(js, &opaque, &left)?,
            super::super::at(js, &opaque, &right)?,
        )?))
    }

    fn finalize(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let slot = super::super::at(js, &js.get_static(state, "slots")?, &js.get_static(raw, "id")?)?;
        let operation = js.get_static(&slot, "operation")?;
        let reason = js.get_static(raw, "reason")?;
        if js.nullish(&reason) {
            self.end(operation, js.string("success"), js.undefined())?;
            return Ok(js.boolean(false));
        }
        let error = js.new_instance("Error", &[reason])?;
        self.end(operation, js.string("error"), error.clone())?;
        self.log(js.get_static(&slot, "name")?, error)?;
        Ok(js.boolean(js.equal(
            &js.get_static(&js.get_static(&slot, "registration")?, "onFailure")?,
            &js.string("block"),
        )))
    }
}

fn project<J: Js>(js: J, data: &J::Value, result: &J::Value) -> JsResult<J> {
    let state = js.get_static(data, "state")?;
    let slot = js.record_static(&[
        ("name", js.get_static(data, "name")?),
        ("registration", js.get_static(data, "registration")?),
        ("operation", js.get_static(result, "operation")?),
    ])?;
    let slots = js.get_static(&state, "slots")?;
    let index = js.call_static(&slots, "push", &[slot])?;
    let output = js.object()?;
    let opaque = js.get_static(&state, "opaque")?;
    let fields = js.call_static(
        &js.global_value("Object")?,
        "entries",
        &[js.get_static(result, "output")?],
    )?;
    for row in js.elements(&fields)? {
        let key = js.text(&js.get_static(&row, "0")?).unwrap_or_default();
        let mut value = js.get_static(&row, "1")?;
        if js.is_undefined(&value) {
            continue;
        }
        if matches!(key.as_str(), "updatedArgs" | "updatedResult") {
            let length = js.call_static(&opaque, "push", &[value])?;
            value = js.number(js.numeric(&length).unwrap_or_default() - 1.0);
        }
        js.set(&output, &key, &value)?;
    }
    js.record_static(&[
        ("id", js.number(js.numeric(&index).unwrap_or_default() - 1.0)),
        ("output", output),
    ])
}
