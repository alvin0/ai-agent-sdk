use super::{Js, JsResult, Results, budget, find, next, sync_iterator};
use crate::js_glue::callback::bind_callback;

impl<J: Js> Results<J> {
    pub(super) fn capture(&self, [recipient, members, targets, retained]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let retained = js.is_undefined(&retained) || js.truthy(&retained);
        let maximum = budget(js.numeric(&js.get(&targets, "length")?).unwrap_or_default());
        let data = js.record(&[
            ("instance", self.instance.clone()),
            ("hooks", self.hooks.clone()),
            ("recipient", recipient),
            ("claims", js.array(&[])?),
            ("results", js.array(&[])?),
            ("targets", targets),
        ])?;
        let collect = bind_callback(js, &data, move |[data, members, _]| {
            let results = context(js, &data)?;
            let targets = js.get(&data, "targets")?;
            let selected = if retained {
                results.select(&members, &targets)?
            } else {
                filter(js, &members, &targets)?
            };
            let taken = js.call(
                &results.instance,
                "take",
                &[js.get(&data, "recipient")?, selected.clone(), js.number(maximum)],
            )?;
            let rows = js.elements(&taken)?;
            js.call(&js.get(&data, "results")?, "push", &rows)?;
            let claims = js.get(&data, "claims")?;
            for row in rows {
                let member = find(js, &selected, js.get(&row, "worker")?)?;
                let claim = js.record(&[
                    ("name", js.get(&member, "name")?),
                    ("outcome", js.get(&member, "outcome")?),
                ])?;
                js.call(&claims, "push", &[claim])?;
            }
            Ok(js.undefined())
        })?;
        js.invoke(&collect, &js.undefined(), &[members])?;
        self.call("collectors", "add", std::slice::from_ref(&collect))?;
        js.define(&data, "collect", &collect)?;
        let take = bind_callback(js, &data, move |[data, _, _]| {
            clear(js, &js.get(&data, "claims")?)?;
            js.call(&js.get(&data, "results")?, "splice", &[js.number(0.0)])
        })?;
        let release = bind_callback(js, &data, move |[data, _, _]| context(js, &data)?.release(&data))?;
        let close = bind_callback(js, &data, move |[data, _, _]| {
            context(js, &data)?.call("collectors", "delete", &[js.get(&data, "collect")?])?;
            Ok(js.undefined())
        })?;
        js.record(&[("take", take), ("release", release), ("close", close)])
    }

    pub(super) fn publish(&self, members: J::Value) -> JsResult<J> {
        let js = self.js;
        let iterator = self.call("collectors", "values", &[])?;
        while let Some(collect) = next(js, &iterator)? {
            js.invoke(&collect, &js.undefined(), std::slice::from_ref(&members))?;
        }
        Ok(js.undefined())
    }

    fn release(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        let recipient = js.get(data, "recipient")?;
        let claims = js.get(data, "claims")?;
        let iterator = sync_iterator(js, &claims)?;
        while let Some(claim) = next(js, &iterator)? {
            let name = js.get(&claim, "name")?;
            let outcome = js.get(&claim, "outcome")?;
            let released = self.call("claims", "release", &[recipient.clone(), name.clone(), outcome.clone()])?;
            if js.truthy(&released) {
                let slots = self.released(&recipient)?;
                js.call(&slots, "retain", &[name, outcome, js.number(256.0)])?;
            }
        }
        clear(js, &claims)?;
        clear(js, &js.get(data, "results")?)?;
        Ok(js.undefined())
    }

    fn released(&self, recipient: &J::Value) -> JsResult<J> {
        let js = self.js;
        let slots = self.call("released", "get", std::slice::from_ref(recipient))?;
        if !js.is_undefined(&slots) {
            return Ok(slots);
        }
        let slots = self.slots()?;
        self.call("released", "set", &[recipient.clone(), slots.clone()])?;
        Ok(slots)
    }

    pub(super) fn take_released(&self, recipient: J::Value, targets: &J::Value) -> JsResult<J> {
        let js = self.js;
        let released = self.call("released", "get", std::slice::from_ref(&recipient))?;
        let claims = js.new_instance("Map", &[])?;
        if js.is_undefined(&released) {
            return Ok(claims);
        }
        let iterator = sync_iterator(js, targets)?;
        while let Some(name) = next(js, &iterator)? {
            let outcome = js.call(&released, "get", std::slice::from_ref(&name))?;
            if !js.is_undefined(&outcome) {
                js.call(&claims, "set", &[name.clone(), outcome])?;
                js.call(&released, "delete", &[name])?;
            }
        }
        if js.equal(&js.get(&released, "size")?, &js.number(0.0)) {
            js.call(&released, "clear", &[])?;
            self.call("released", "delete", &[recipient])?;
        }
        Ok(claims)
    }
}

fn context<J: Js>(js: J, data: &J::Value) -> JsResult<J, Results<J>> {
    Ok(Results {
        js,
        instance: js.get(data, "instance")?,
        hooks: js.get(data, "hooks")?,
    })
}

fn clear<J: Js>(js: J, array: &J::Value) -> JsResult<J, ()> {
    js.set(array, "length", &js.number(0.0))
}

fn filter<J: Js>(js: J, members: &J::Value, targets: &J::Value) -> JsResult<J> {
    let matches = bind_callback(js, targets, move |[targets, member, _]| {
        js.call(&targets, "includes", &[js.get(&member, "name")?])
    })?;
    js.call(members, "filter", &[matches])
}
