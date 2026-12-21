use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    session::{freeze, property},
};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let options = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let constructor = js.get(&hooks, "DiagnosticRingBudget")?;
    if js.is_undefined(&constructor) {
        return Err(js.error(
            "Error",
            "The @alvin0/ai-agent-sdk-core package requires the Rust diagnostic ring",
        ));
    }
    let budget = match create_budget(js, &constructor, &options, &hooks) {
        Ok(budget) => budget,
        Err(error) => {
            js.caught(error)?;
            return Err(js.throw(js.construct(&js.get(&hooks, "DeliveryDataError")?, &[])?));
        }
    };
    let state = js.record(&[
        ("budget", budget),
        ("hooks", hooks),
        ("events", js.array(&[])?),
        ("cursor", js.number(0.0)),
    ])?;
    for name in ["record", "seal", "snapshot"] {
        let method = callback_with(js, &state, move |js, state, args| {
            let ring = Ring { js, state };
            match name {
                "record" => ring.record(args.first().cloned().unwrap_or_else(|| js.undefined())),
                "seal" => ring.seal(),
                _ => ring.snapshot(),
            }
        })?;
        property(js, &owner, name, ("value", method))?;
    }
    Ok(js.undefined())
}

fn create_budget<J: Js>(js: J, constructor: &J::Value, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let limits = js.get(hooks, "DIAGNOSTIC_LIMITS")?;
    let count = js.get(hooks, "count")?;
    let read = |key, default| {
        let option = js.get(options, key)?;
        let value = if js.nullish(&option) {
            js.get(&limits, default)?
        } else {
            option
        };
        js.invoke(&count, &js.undefined(), &[value])
    };
    js.construct(constructor, &[read("maxEvents", "events")?, read("maxBytes", "bytes")?])
}

struct Ring<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Ring<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.get("hooks")?, key)?, &js.undefined(), args)
    }

    fn record(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let arg = std::slice::from_ref(&event);
        if !js.truthy(&self.hook("isPreparedEvent", arg)?) {
            return Err(js.throw(js.construct(&js.get(&self.get("hooks")?, "DeliveryDataError")?, &[])?));
        }
        let size = self.hook("reusablePreparedEventBytes", arg)?;
        let size = if js.nullish(&size) {
            self.hook("serializedEventBytes", arg)?
        } else {
            size
        };
        let budget = self.get("budget")?;
        if js.is_undefined(&budget) {
            return Ok(js.boolean(false));
        }
        let evicted = js.call(&budget, "record", &[size])?;
        let evicted = js.numeric(&evicted).unwrap_or(-1.0);
        if evicted < 0.0 {
            return Ok(js.boolean(false));
        }
        let mut cursor = js.numeric(&self.get("cursor")?).unwrap_or_default() + evicted;
        let events = self.get("events")?;
        let length = js.numeric(&js.get(&events, "length")?).unwrap_or_default();
        if cursor >= 256.0 && cursor * 2.0 >= length {
            js.call(&events, "splice", &[js.number(0.0), js.number(cursor)])?;
            cursor = 0.0;
        }
        js.set(&self.state, "cursor", &js.number(cursor))?;
        js.call(&events, "push", &[event])?;
        Ok(js.boolean(true))
    }

    fn seal(&self) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&self.get("closed")?) {
            js.set(&self.state, "closed", &self.snapshot()?)?;
            js.opt_call(&self.get("budget")?, "free", &[])?;
            js.set(&self.state, "budget", &js.undefined())?;
        }
        Ok(js.undefined())
    }

    fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let closed = self.get("closed")?;
        if !js.is_undefined(&closed) {
            return Ok(closed);
        }
        let events = freeze(js, js.call(&self.get("events")?, "slice", &[self.get("cursor")?])?)?;
        let length = js.get(&events, "length")?;
        let counters = js.call(&self.get("budget")?, "counters", &[])?;
        let read = |key| {
            let count = js.get(&counters, key)?;
            Ok(if js.is_undefined(&count) { js.number(0.0) } else { count })
        };
        freeze(
            js,
            js.record(&[
                ("events", events),
                ("retainedEvents", length),
                ("retainedBytes", read("0")?),
                ("evictedEvents", read("1")?),
                ("evictedBytes", read("2")?),
            ])?,
        )
    }
}
