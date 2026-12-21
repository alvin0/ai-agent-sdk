mod capture;
mod compact;

use super::{Js, JsResult, overlay, sync_iterator};
use crate::team::compact_results::budget;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let instance = js.get(&args, "1")?;
    let first = js.get(&args, "2")?;
    let second = js.get(&args, "3")?;
    let third = js.get(&args, "4")?;
    let results = Results { js, instance, hooks };
    match op.as_str() {
        "init" => results.init(),
        "statusOnly" => status_only(js, &first),
        "take" => results.take(first, &second, &third),
        "isDelivered" => results.delivered(first, &second),
        "takeReleased" => results.take_released(first, &second),
        "capture" => results.capture([first, second, third, js.get(&args, "5")?]),
        "publish" => results.publish(first),
        "archive" => results.archive(first),
        "forget" => results.call("archived", "delete", &[first]),
        "retained" => results.call("archived", "get", &[first]),
        "select" => results.select(&first, &second),
        "clear" => results.clear(),
        _ => Err(js.error("TypeError", "Unknown team result command")),
    }
}

struct Results<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Results<J> {
    fn init(&self) -> JsResult<J> {
        let js = self.js;
        js.set(
            &self.instance,
            "claims",
            &js.call(&self.hooks, "createResultClaims", &[])?,
        )?;
        js.set(&self.instance, "released", &js.new_instance("Map", &[])?)?;
        js.set(&self.instance, "collectors", &js.new_instance("Set", &[])?)?;
        js.set(&self.instance, "archived", &self.slots()?)?;
        Ok(js.undefined())
    }

    fn slots(&self) -> JsResult<J> {
        self.js.construct(&self.js.get(&self.hooks, "TeamSlots")?, &[])
    }

    fn call(&self, field: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.instance, field)?, method, args)
    }

    fn take(&self, recipient: J::Value, members: &J::Value, maximum: &J::Value) -> JsResult<J> {
        let js = self.js;
        let maximum = if js.nullish(maximum) {
            budget(js.numeric(&js.get(members, "length")?).unwrap_or_default())
        } else {
            js.numeric(&js.global_call("Number", std::slice::from_ref(maximum))?)
                .unwrap_or_default()
        };
        // Use flatMap to preserve sparse arrays, initial length, and reentrant mutations.
        let input = js.record(&[("owner", self.instance.clone()), ("recipient", recipient)])?;
        let select = crate::js_glue::callback::bind_callback(js, &input, move |[input, member, _]| {
            let instance = js.get(&input, "owner")?;
            let recipient = js.get(&input, "recipient")?;
            let results = Self {
                js,
                instance,
                hooks: js.undefined(),
            };
            results.take_member(recipient, member, maximum)
        })?;
        js.call(members, "flatMap", &[select])
    }

    fn take_member(&self, recipient: J::Value, member: J::Value, maximum: f64) -> JsResult<J> {
        let js = self.js;
        let outcome = js.get(&member, "outcome")?;
        if js.is_undefined(&outcome)
            || js.equal(&js.get(&member, "status")?, &js.string("pending"))
            || js.equal(&js.get(&member, "status")?, &js.string("running"))
            || !js.truthy(&self.call(
                "claims",
                "claim",
                &[recipient, js.get(&member, "name")?, outcome.clone()],
            )?)
        {
            return js.array(&[]);
        }
        let name = js.get(&member, "name")?;
        let status = js.get(&outcome, "status")?;
        let status = if js.nullish(&status) {
            js.get(&outcome, "kind")?
        } else {
            status
        };
        let result = js.record(&[("worker", name), ("status", status)])?;
        js.spread(&result, compact::fields(js, &outcome, maximum)?)?;
        Ok(result)
    }

    fn delivered(&self, recipient: J::Value, member: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&js.get(member, "outcome")?) {
            return Ok(js.boolean(false));
        }
        self.call(
            "claims",
            "isClaimed",
            &[recipient, js.get(member, "name")?, js.get(member, "outcome")?],
        )
    }

    fn archive(&self, member: J::Value) -> JsResult<J> {
        let js = self.js;
        self.call("claims", "forgetRecipient", &[js.get(&member, "name")?])?;
        let released = self.call("released", "get", &[js.get(&member, "name")?])?;
        js.opt_call(&released, "clear", &[])?;
        self.call("released", "delete", &[js.get(&member, "name")?])?;
        let name = js.get(&member, "name")?;
        let archived = overlay(js, member, &[("status", js.string("idle"))])?;
        let oldest = self.call("archived", "retain", &[name, archived, js.number(256.0)])?;
        if !js.is_undefined(&oldest) {
            self.call("claims", "forgetWorker", &[oldest])?;
        }
        Ok(js.undefined())
    }

    fn select(&self, members: &J::Value, targets: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut selected = Vec::new();
        for name in js.elements(targets)? {
            let member = find(js, members, name.clone())?;
            let member = if js.nullish(&member) {
                self.call("archived", "get", &[name])?
            } else {
                member
            };
            if !js.is_undefined(&member) {
                selected.push(member);
            }
        }
        js.array(&selected)
    }

    fn clear(&self) -> JsResult<J> {
        let js = self.js;
        for name in ["claims", "archived", "collectors"] {
            self.call(name, "clear", &[])?;
        }
        let iterator = self.call("released", "values", &[])?;
        while let Some(slots) = next(js, &iterator)? {
            js.call(&slots, "clear", &[])?;
        }
        self.call("released", "clear", &[])
    }
}

fn find<J: Js>(js: J, members: &J::Value, name: J::Value) -> JsResult<J> {
    let matches = crate::js_glue::callback::bind_callback(js, &name, move |[name, member, _]| {
        Ok(js.boolean(js.equal(&js.get(&member, "name")?, &name)))
    })?;
    js.call(members, "find", &[matches])
}

fn next<J: Js>(js: J, iterator: &J::Value) -> JsResult<J, Option<J::Value>> {
    let item = js.call(iterator, "next", &[])?;
    if js.truthy(&js.get(&item, "done")?) {
        return Ok(None);
    }
    js.get(&item, "value").map(Some)
}

fn status_only<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    js.get(member, "outcome")?;
    let metadata = js.object()?;
    js.copy_except(&metadata, member, &["outcome"])?;
    Ok(metadata)
}
