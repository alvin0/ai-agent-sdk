use super::{Flow, Js, JsResult};
use crate::js_glue::Type;
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn entry(&self, op: &str, input: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        match op {
            "inputs" => self.save_view(input, js.undefined()),
            "memberSnapshot" => {
                let purpose = self.bind(&js.undefined(), Self::member_purpose)?;
                let packet = self.capture_entry(input, purpose, js.undefined())?;
                js.parse(js.get_static(&packet, "packet")?)
            }
            "limits" => {
                let packet = self.snapshot(input, "options")?;
                let empty = js.get_static(&self.admission(&packet)?, "emptyLimits")?;
                if js.truthy(&empty) {
                    js.freeze_object(empty)
                } else {
                    js.get_static(&js.get_static(&packet, "value")?, "runtimeLimits")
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
        let js = self.js;
        // Keep the captured identities with the options, also for data that is
        // read after a promise turn. Replacing the options changes the key.
        let [registry, trace, hooks, team, limits] = js.read_slots(
            &options,
            ["registry", "trace", "lifecycleHooks", "team", "runtimeLimits"],
        )?;
        let view = js.record_static(&[
            ("supported", supported),
            ("registry", registry),
            ("traceId", js.opt_get_static(&trace, "traceId")?),
            ("lifecycleHooks", hooks),
            ("team", team),
            (
                "maxModelRequestBytes",
                js.opt_get_static(&limits, "maxModelRequestBytes")?,
            ),
            ("userInputTimeoutMs", js.opt_get_static(&limits, "userInputTimeoutMs")?),
        ])?;
        self.map("admitted", "set", &[options, view.clone()])?;
        Ok(view)
    }
    fn snapshot(&self, input: J::Value, purpose: &str) -> JsResult<J> {
        self.capture_entry(input, self.js.string(purpose), self.js.undefined())
    }
    /// Read the caller's options once. A purpose is a fact, or a callback that
    /// gets the captured view.
    fn capture_entry(&self, input: J::Value, purpose: J::Value, keys: J::Value) -> JsResult<J> {
        let layout = self.js.get_static(&self.host, "entryLayout")?;
        self.h("entrySnapshot", &[input, purpose, layout, keys])
    }
    fn worker_purpose(&self, worker: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let options = args.first().cloned().unwrap_or_else(|| self.js.undefined());
        self.js
            .record_static(&[("worker", self.profile_facts(worker, &options)?)])
    }
    fn member_purpose(&self, _: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let options = args.first().cloned().unwrap_or_else(|| js.undefined());
        let member = js.object()?;
        let dynamic = self.dynamic_team(&options)?;
        self.member_capabilities(&member, &options, dynamic)?;
        js.record_static(&[("member", member)])
    }
    /// A team whose controls depend on the request needs a new catalog for each one.
    fn dynamic_team(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let team = js.get_static(options, "team")?;
        if js.nullish(&team) {
            return Ok(js.boolean(false));
        }
        let filter = js.get_static(&js.get_static(&team, "team")?, "filterCatalog")?;
        Ok(js.boolean(!js.is_undefined(&filter)))
    }
    fn member_capabilities(&self, target: &J::Value, options: &J::Value, dynamic: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let factory = js.opt_get_static(&js.get_static(options, "imageRetention")?, "placeholder")?;
        let [deep, input] = js.read_slots(&self.runtime, ["deepToolSchema", "userInputToolSchema"])?;
        let broker = js.get_static(options, "userInput")?;
        let callable = |value| js.boolean(js.type_of(value) == Type::Function);
        let custom = !js.is_undefined(&factory);
        let standard = custom && js.equal(&factory, &self.h("imagePlaceholderHandle", &[])?);
        js.extend(
            target,
            &[
                ("deep", callable(&deep)),
                ("input", callable(&input)),
                ("broker", js.boolean(!js.is_undefined(&broker))),
                ("dynamic", dynamic),
                ("placeholder", js.boolean(custom)),
                ("standard", js.boolean(standard)),
            ],
        )
    }
    fn admission(&self, packet: &J::Value) -> JsResult<J> {
        let js = self.js;
        let plan =
            js.parse(js.call_static(&self.runtime, "admitSessionEntry", &[js.get_static(packet, "packet")?])?)?;
        let fault = js.opt_get_static(&plan, "error")?;
        if js.truthy(&fault) {
            let ctor = js.text(&js.get_static(&fault, "name")?).unwrap_or_default();
            return Err(js.throw(js.named_error(&ctor, js.get_static(&fault, "message")?)?));
        }
        Ok(plan)
    }
    fn options_entry(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let worker = self.map("constructingWorkers", "get", from_ref(&input))?;
        let packet = if js.truthy(&worker) {
            let purpose = self.bind(&worker, Self::worker_purpose)?;
            self.capture_entry(input, purpose, js.undefined())?
        } else {
            self.snapshot(input, "options")?
        };
        let plan = self.admission(&packet)?;
        let mut options = js.get_static(&packet, "value")?;
        if self.flag(&plan, "normalize")? {
            let patch = self.option_patch(&plan, &options)?;
            let normalized = js.object()?;
            js.spread(&normalized, options)?;
            js.spread(&normalized, patch)?;
            options = js.freeze_object(normalized)?;
        }
        self.save_view(options.clone(), js.get_static(&plan, "supported")?)?;
        let profile = js.get_static(&plan, "profile")?;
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
            if !js.equal(&js.opt_get_static(&prior, "grant")?, grant) {
                let permit = js.record_static(&[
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
            || !js.equal(&js.get_static(&permit, "options")?, options)
            || !js.equal(&js.get_static(&permit, "method")?, method)
            || !js.truthy(lease)
        {
            return Ok(js.undefined());
        }
        let grant = js.get_static(&permit, "grant")?;
        let facts = js.get_static(&grant, "reusable")?;
        let live = js.record_static(&[
            ("sealed", js.boolean(js.truthy(&js.get_static(lease, "sealed")?))),
            ("keys", js.get_static(keys, "length")?),
            ("dynamic", dynamic.clone()),
        ])?;
        let pairs = self.h("leasePairs", &[lease.clone(), live, facts])?;
        for [actual, expected] in js.elements(&pairs)?.as_chunks::<2>().0 {
            if !js.equal(actual, expected) {
                return Ok(js.undefined());
            }
        }
        js.record_static(&[("grant", grant), ("invocation", js.freeze_object(js.object()?)?)])
    }
    pub(super) fn invocation_entry(&self, definition: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [options, input, _, rest @ ..] = args else {
            return Err(js.error("TypeError", "Missing invocation"));
        };
        let dynamic = self.dynamic_team(options)?;
        let keys = js.call_static(&js.global_value("Reflect")?, "ownKeys", from_ref(input))?;
        let prior = self.reusable(args, &keys, &dynamic)?;
        if !js.is_undefined(&prior) {
            return Ok(prior);
        }
        let lease = rest.first().cloned().unwrap_or_else(|| js.undefined());
        let programs = !js.is_undefined(&js.get_static(options, "experimentalPrograms")?);
        let view = self.map("admitted", "get", from_ref(options))?;
        let mut supported = js.opt_get_static(&view, "supported")?;
        if js.nullish(&supported) {
            supported = js.get_static(
                &self.admission(&self.snapshot(options.clone(), "support")?)?,
                "supported",
            )?;
        }
        let [mode, output] = js.read_slots(&definition, ["mode", "outputFormat"])?;
        let format = js.opt_get_static(&output, "type")?;
        let facts = js.object()?;
        js.spread(&facts, lease)?;
        js.extend(
            &facts,
            &[
                ("programs", js.boolean(programs)),
                ("supported", supported),
                ("mode", mode),
                (
                    "format",
                    if js.type_of(&format) == Type::String {
                        format
                    } else {
                        js.undefined()
                    },
                ),
            ],
        )?;
        self.member_capabilities(&facts, options, dynamic)?;
        let purpose = js.record_static(&[("invocation", facts)])?;
        let packet = self.capture_entry(input.clone(), purpose, keys)?;
        let grant = self.admission(&packet)?;
        if !js.truthy(&grant) {
            return Ok(js.undefined());
        }
        js.record_static(&[("grant", grant), ("invocation", js.get_static(&packet, "value")?)])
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
