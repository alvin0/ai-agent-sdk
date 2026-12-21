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
            js.set(&self.state, "workerStarted", &js.boolean(true))?;
        }
        let registrations = js.invoke(
            &self.get("registrations")?,
            &js.undefined(),
            std::slice::from_ref(&event),
        )?;
        let state = js.record(&[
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
        let input = js.record(&[("event", event)])?;
        let result = job.wait_result(self.hooks.task("hookFire", input, effects)).await?;
        let object = js.global_value("Object")?;
        let opaque = js.get(&state, "opaque")?;
        for field in ["updatedArgs", "updatedResult"] {
            if js.truthy(&js.call(&object, "hasOwn", &[result.clone(), js.string(field)])?) {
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
                let event = js.get(state, "event")?;
                self.end(self.start(event.clone())?, js.string("error"), error.clone())?;
                self.log(event, error)
            }
            "invoke" => self.invoke_slot(state, &raw),
            "same" => self.same(state, &raw),
            "finalize" => self.finalize(state, &raw),
            "publish" => self.publish(js.get(state, "event")?, &raw, js.get(state, "at")?),
            _ => {
                if js.nullish(&self.get("stopReason")?) {
                    js.set(&self.state, "stopReason", &raw)?;
                }
                Ok(js.undefined())
            }
        }
    }

    fn select(&self, state: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let hooks = self.hooks.clone();
        let event = js.get(state, "event")?;
        let payload = js.get(state, "payload")?;
        let select = js.function(move |[registration, index, _]| {
            let matcher = js.get(&registration, "matcher")?;
            if js.truthy(&values::matches(&hooks, event.clone(), payload.clone(), matcher)?) {
                return js.array(&[js.record(&[("index", index), ("name", js.get(&registration, "id")?)])?]);
            }
            js.array(&[])
        })?;
        js.call(&js.get(state, "registrations")?, "flatMap", &[select])
    }

    fn identity(&self, state: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let output = overlay(js, self.get("identity")?, &[])?;
        js.spread(&output, js.get(state, "at")?)?;
        Ok(output)
    }

    fn copy_input(&self, state: &J::Value, count: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let fields = self.identity(state)?;
        js.spread(&fields, js.get(state, "payload")?)?;
        js.set(&fields, "hookEventName", &js.get(state, "event")?)?;
        let snapshot = js.global_call("structuredClone", &[fields])?;
        let clone = bind_callback(js, &snapshot, move |[snapshot, _, index]| {
            if js.equal(&index, &js.number(0.0)) {
                Ok(snapshot)
            } else {
                js.global_call("structuredClone", &[snapshot])
            }
        })?;
        let inputs = js.call(
            &js.global_value("Array")?,
            "from",
            &[js.record(&[("length", count)])?, clone],
        )?;
        js.set(state, "inputs", &inputs)?;
        Ok(js.undefined())
    }

    fn invoke_slot(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let event = js.get(state, "event")?;
        let name = js.get(raw, "name")?;
        let signal = js.get(state, "signal")?;
        let registration = super::super::at(js, &js.get(state, "registrations")?, &js.get(raw, "index")?)?;
        let parent = if js.truthy(&js.get(&registration, "async")?) && !js.truthy(&js.get(&signal, "aborted")?) {
            js.combine_abort_signals(&[self.get("signal")?, js.get(&self.inbox("controller")?, "signal")?])?
        } else {
            signal
        };
        let input = super::super::at(js, &js.get(state, "inputs")?, &js.get(raw, "position")?)?;
        let policy = js.record(&[("event", event.clone()), ("name", name.clone()), ("parent", parent)])?;
        let pending = self.invoke(registration.clone(), input, policy)?;
        if js.truthy(&js.get(&registration, "async")?) {
            self.queue(state, pending, (event, name))
        } else {
            self.slot_result(state, pending, (name, registration))
        }
    }

    fn queue(&self, state: &J::Value, pending: J::Value, (event, name): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.hooks.js;
        let entry = js.record(&[("event", event), ("name", name), ("position", self.identity(state)?)])?;
        js.call(&self.inbox("pending")?, "push", std::slice::from_ref(&entry))?;
        let delivered = bind_callback(js, &entry, move |[entry, value, _]| {
            js.set(&entry, "result", &value)?;
            Ok(js.undefined())
        })?;
        let dropped = bind_callback(js, &entry, move |[entry, _, _]| {
            js.set(&entry, "result", &js.null())?;
            Ok(js.undefined())
        })?;
        js.call(&pending, "then", &[delivered, dropped])?;
        Ok(js.null())
    }

    fn slot_result(
        &self,
        state: &J::Value,
        pending: J::Value,
        (name, registration): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let data = js.record(&[("state", state.clone()), ("name", name), ("registration", registration)])?;
        let callback = bind_callback(js, &data, move |[data, result, _]| project(js, &data, &result))?;
        js.call(&pending, "then", &[callback])
    }

    fn same(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let left = js.get(raw, "1")?;
        let right = js.get(raw, "2")?;
        if js.equal(&js.get(raw, "0")?, &js.string("updatedPrompt")) {
            return js.call(&js.global_value("Object")?, "is", &[left, right]);
        }
        let opaque = js.get(state, "opaque")?;
        Ok(js.boolean(values::same(
            js,
            super::super::at(js, &opaque, &left)?,
            super::super::at(js, &opaque, &right)?,
        )?))
    }

    fn finalize(&self, state: &J::Value, raw: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let slot = super::super::at(js, &js.get(state, "slots")?, &js.get(raw, "id")?)?;
        let operation = js.get(&slot, "operation")?;
        let reason = js.get(raw, "reason")?;
        if js.nullish(&reason) {
            self.end(operation, js.string("success"), js.undefined())?;
            return Ok(js.boolean(false));
        }
        let error = js.new_instance("Error", &[reason])?;
        self.end(operation, js.string("error"), error.clone())?;
        self.log(js.get(&slot, "name")?, error)?;
        Ok(js.boolean(js.equal(
            &js.get(&js.get(&slot, "registration")?, "onFailure")?,
            &js.string("block"),
        )))
    }
}

fn project<J: Js>(js: J, data: &J::Value, result: &J::Value) -> JsResult<J> {
    let state = js.get(data, "state")?;
    let slot = js.record(&[
        ("name", js.get(data, "name")?),
        ("registration", js.get(data, "registration")?),
        ("operation", js.get(result, "operation")?),
    ])?;
    let slots = js.get(&state, "slots")?;
    let index = js.call(&slots, "push", &[slot])?;
    let output = js.object()?;
    let opaque = js.get(&state, "opaque")?;
    let fields = js.call(&js.global_value("Object")?, "entries", &[js.get(result, "output")?])?;
    for row in js.elements(&fields)? {
        let key = js.text(&js.get(&row, "0")?).unwrap_or_default();
        let mut value = js.get(&row, "1")?;
        if js.is_undefined(&value) {
            continue;
        }
        if matches!(key.as_str(), "updatedArgs" | "updatedResult") {
            let length = js.call(&opaque, "push", &[value])?;
            value = js.number(js.numeric(&length).unwrap_or_default() - 1.0);
        }
        js.set(&output, &key, &value)?;
    }
    js.record(&[
        ("id", js.number(js.numeric(&index).unwrap_or_default() - 1.0)),
        ("output", output),
    ])
}
