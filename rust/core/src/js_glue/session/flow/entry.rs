use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn entry(&self, op: &str, input: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        match op {
            "inputs" => self.save_view(input, js.undefined()),
            "guards" => {
                let packet = self.snapshot(input, "guards")?;
                let result = js.call(&self.runtime, "admitSessionEntry", &[js.get(&packet, "packet")?])?;
                Ok(js.boolean(js.equal(&result, &js.string("true"))))
            }
            "limits" => {
                let packet = self.snapshot(input, "options")?;
                let empty = js.get(&self.admission(&packet)?, "emptyLimits")?;
                if js.truthy(&empty) {
                    js.freeze_object(empty)
                } else {
                    js.get(&js.get(&packet, "value")?, "runtimeLimits")
                }
            }
            "options" => self.options_entry(input),
            "retain" => self.retain_entry(input, args),
            _ => self.invocation_entry(input, args),
        }
    }
    pub(super) fn session_inputs(&self, options: &J::Value) -> JsResult<J> {
        let view = self.map("admitted", "get", from_ref(options))?;
        if self.js.nullish(&view) {
            self.save_view(options.clone(), self.js.undefined())
        } else {
            Ok(view)
        }
    }
    fn save_view(&self, options: J::Value, supported: J::Value) -> JsResult<J> {
        let view = self.h("sessionView", &[options.clone(), supported])?;
        self.map("admitted", "set", &[options, view.clone()])?;
        Ok(view)
    }
    fn snapshot(&self, input: J::Value, purpose: &str) -> JsResult<J> {
        self.h("admissionSnapshot", &[input, self.js.string(purpose)])
    }
    fn admission(&self, packet: &J::Value) -> JsResult<J> {
        let js = self.js;
        let plan = js.parse(js.call(&self.runtime, "admitSessionEntry", &[js.get(packet, "packet")?])?)?;
        let fault = js.opt_get(&plan, "error")?;
        if js.truthy(&fault) {
            let ctor = js.text(&js.get(&fault, "name")?).unwrap_or_default();
            return Err(js.throw(js.new_instance(&ctor, &[js.get(&fault, "message")?])?));
        }
        Ok(plan)
    }
    fn options_entry(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let worker = self.map("constructingWorkers", "get", from_ref(&input))?;
        let packet = if js.truthy(&worker) {
            self.h("workerSnapshot", &[input, worker])?
        } else {
            self.snapshot(input, "options")?
        };
        let plan = self.admission(&packet)?;
        let mut options = js.get(&packet, "value")?;
        if self.flag(&plan, "normalize")? {
            let patch = self.option_patch(&plan, &options)?;
            options = self.h("normalized", &[options, patch])?;
        }
        self.save_view(options.clone(), js.get(&plan, "supported")?)?;
        let profile = js.get(&plan, "profile")?;
        if js.truthy(&profile) {
            self.map("workerProfiles", "set", &[options.clone(), profile])?;
        }
        Ok(options)
    }
    pub(super) fn retain_entry(&self, session: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [options, method, grant] = args else {
            return Err(js.error("TypeError", "Missing grant"));
        };
        if self.flag(grant, "reusable")? {
            let prior = self.map("permits", "get", from_ref(&session))?;
            if !js.equal(&js.opt_get(&prior, "grant")?, grant) {
                let permit = js.record(&[
                    ("options", options.clone()),
                    ("method", method.clone()),
                    ("grant", grant.clone()),
                ])?;
                self.map("permits", "set", &[session, permit])?;
            }
        }
        Ok(js.undefined())
    }
    fn reusable(&self, args: &[J::Value], keys: &J::Value, dynamic: &J::Value) -> JsResult<J> {
        let js = self.js;
        let [options, _, _, lease, session, method] = args else {
            return Ok(js.undefined());
        };
        if !js.truthy(session) {
            return Ok(js.undefined());
        }
        let permit = self.map("permits", "get", from_ref(session))?;
        if !js.truthy(&permit)
            || !js.equal(&js.get(&permit, "options")?, options)
            || !js.equal(&js.get(&permit, "method")?, method)
            || !js.truthy(lease)
        {
            return Ok(js.undefined());
        }
        let grant = js.get(&permit, "grant")?;
        let facts = js.get(&grant, "reusable")?;
        let pairs = self.h("leaseFacts", &[lease.clone(), keys.clone(), dynamic.clone(), facts])?;
        for [actual, expected] in js.elements(&pairs)?.as_chunks::<2>().0 {
            if !js.equal(actual, expected) {
                return Ok(js.undefined());
            }
        }
        js.record(&[("grant", grant), ("invocation", js.freeze_object(js.object()?)?)])
    }
    pub(super) fn invocation_entry(&self, definition: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [options, input, runtime, rest @ ..] = args else {
            return Err(js.error("TypeError", "Missing invocation"));
        };
        let dynamic = self.h("dynamic", from_ref(options))?;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", from_ref(input))?;
        let prior = self.reusable(args, &keys, &dynamic)?;
        if !js.is_undefined(&prior) {
            return Ok(prior);
        }
        let lease = rest.first().cloned().unwrap_or_else(|| js.undefined());
        let programs = !js.is_undefined(&js.get(options, "experimentalPrograms")?);
        let view = self.map("admitted", "get", from_ref(options))?;
        let mut supported = js.opt_get(&view, "supported")?;
        if js.nullish(&supported) {
            supported = js.get(
                &self.admission(&self.snapshot(options.clone(), "support")?)?,
                "supported",
            )?;
        }
        let packet = self.h(
            "invocationSnapshot",
            &[
                input.clone(),
                keys,
                lease,
                js.boolean(programs),
                supported,
                definition,
                options.clone(),
                runtime.clone(),
                dynamic,
            ],
        )?;
        let grant = self.admission(&packet)?;
        if !js.truthy(&grant) {
            return Ok(js.undefined());
        }
        js.record(&[("grant", grant), ("invocation", js.get(&packet, "value")?)])
    }
}

impl<J: Js> Flow<J> {
    fn option_patch(&self, plan: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let patch = js.object()?;
        for (flag, key, resolve) in [
            ("image", "imageRetention", "resolveImageRetention"),
            ("rendering", "toolErrorRendering", "resolveToolErrorRendering"),
        ] {
            if self.flag(plan, flag)? {
                js.set(&patch, key, &self.h(resolve, &[js.get(options, key)?])?)?;
            }
        }
        Ok(patch)
    }
}
