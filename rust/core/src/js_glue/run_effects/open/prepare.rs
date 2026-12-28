use super::{Catalog, Features, Js, JsResult, Open, Request};
use crate::js_glue::{callback::member, image_retention_options::engine_images, request_facts};
impl<J: Js> Open<J> {
    pub(super) fn catalog(&self, pinned: J::Value) -> JsResult<J, Catalog<J::Value>> {
        let js = self.js;
        let source = self.option("tools")?;
        let table = pinned.clone();
        let catalog = if js.truthy(&table) {
            member(js, &js.global_value("Array")?, "from")?(&[js.call_static(&table, "values", &[])?])?
        } else {
            js.array(&[])?
        };

        Ok(Catalog {
            source,
            table,
            pinned,
            catalog,
        })
    }
    pub(super) fn request(&self, tools: &J::Value, scope: &J::Value) -> JsResult<J, Request<J::Value>> {
        let js = self.js;
        let schemas = js.call_static(tools, "map", &[js.get_static(&self.ports, "toolSchema")?])?;
        if js.truthy(&self.flag("selfCheck")?) {
            member(js, &schemas, "push")?(&[self.call("selfCheckSchema", &[])?])?;
        }
        if js.truthy(&self.plan("ask")?) {
            member(js, &schemas, "push")?(&[self.call("clarificationSchema", &[self.flag("interactive")?])?])?;
        }
        let native = self.option("nativeTools")?;
        let all = if js.nullish(&native) {
            js.call_static(&schemas, "slice", &[])?
        } else {
            js.call_static(&schemas, "concat", std::slice::from_ref(&native))?
        };
        let system = self.plan("system")?;
        let forced = self.plan("forcedSystem")?;
        let request = self.call(
            "turnRequest",
            &[
                self.options.clone(),
                system.clone(),
                request_facts::tools(js, &all)?,
                js.get_static(scope, "signal")?,
            ],
        )?;

        Ok(Request {
            system,
            forced,
            schemas,
            all,
            request,
        })
    }
    pub(super) fn configure(&self, tools: &J::Value, has_snapshot: bool, lifecycle: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let config = self.save("config", self.flag("config")?)?;
        let model = self.option("config")?;
        for k in ["provider", "model"] {
            // The registry refuses a missing name. The run reports that like any failed request.
            let name = js.text(&js.get_static(&model, k)?).unwrap_or_default();
            js.set_static(&config, k, &js.string(&name))?;
        }
        let modalities = js.get_static(&model, "inputModalities")?;
        js.set_static(&config, "projectInputs", &js.boolean(!js.nullish(&modalities)))?;
        let images = self
            .call("resolveImageRetention", &[self.option("imageRetention")?])
            .or_else(|e| {
                let reason = js.caught(e)?;
                self.save("refused", js.boolean(true))?;
                Err(js.throw(reason))
            })?;
        if !js.is_undefined(&images) {
            let images = engine_images(js, &images, &self.call("imagePlaceholderHandle", &[])?)?;
            js.set_static(&config, "images", &images)?;
        }
        js.set_static(&config, "mode", &self.plan("mode")?)?;
        let finalize = self.option("finalize")?;
        if !js.nullish(&finalize) && !js.truthy(&self.flag("inline")?) {
            let tools = js.get_static(&finalize, "tools")?;
            let tools = if js.nullish(&tools) { js.array(&[])? } else { tools };
            let tools = js.call_static(&js.global_value("Array")?, "from", &[tools])?;
            js.set_static(&config, "finalizeTools", &tools)?;
        }
        js.set_static(
            &config,
            "tools",
            &self.call("toolRegistrations", std::slice::from_ref(tools))?,
        )?;
        js.set_static(
            &config,
            "contextSections",
            &self.call("contextRegistrations", &[self.option("contextSections")?])?,
        )?;
        // The limits of the hooks are checked only for a run that has some.
        let mut hooked = false;
        for key in ["hooks", "contextSections", "lifecycleHooks"] {
            hooked |= !js.is_undefined(&self.option(key)?);
        }
        if hooked {
            let timing = self.call("hookTiming", std::slice::from_ref(&self.options))?;
            js.set_static(&config, "hookTiming", &timing)?;
        }
        js.set_static(
            &config,
            "hooks",
            &self.call("turnHooks", &[self.options.clone(), js.boolean(has_snapshot)])?,
        )?;
        js.set_static(
            &config,
            "toolPolicy",
            &self.call("toolPolicyRegistrations", &[self.option("interceptors")?])?,
        )?;
        js.set_static(&config, "lifecycle", &js.opt_get_static(lifecycle, "metadata")?)?;

        Ok(())
    }
    pub(super) fn bind_catalog(
        &self,
        catalog: Catalog<J::Value>,
        programs: &J::Value,
        prepared: &Request<J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let Catalog {
            table,
            pinned,
            source,
            catalog,
        } = catalog;
        let Request {
            all,
            schemas,
            request,
            forced,
            ..
        } = prepared;
        let state = js.record_static(&[
            ("host", self.ports.clone()),
            ("table", table),
            ("pinned", pinned),
            ("programs", programs.clone()),
            ("source", source),
            ("catalog", catalog),
            ("modelTools", all.clone()),
            ("schemas", schemas.clone()),
            ("request", request.clone()),
            ("bytes", self.flag("requestBytes")?),
            ("forcedSystem", forced.clone()),
        ])?;
        if !js.is_undefined(programs) {
            js.set_static(&state, "question", &self.plan("ask")?)?;
        }
        super::super::engine::turn_catalog(js, state)
    }
    pub(super) fn command(&self, ids: &J::Value, catalog_host: &J::Value, features: Features<J::Value>) -> JsResult<J> {
        let js = self.js;
        let Features {
            parent,
            programs,
            lifecycle,
            ..
        } = features;
        let command = self.save("command", js.object()?)?;
        let set = |key, value| js.set_static(&command, key, &value);
        for key in ["runId", "traceId", "reportTraceId", "spanId"] {
            set(key, js.get_static(ids, key)?)?;
        }
        set("stamp", self.call("workStamp", &[self.flag("measure")?])?)?;
        if js.is_undefined(&parent) {
            set("ownedSignal", js.boolean(true))?;
        }
        set("captureRequestCatalog", js.get_static(catalog_host, "capture")?)?;
        if !js.is_undefined(&programs) {
            set("programs", programs)?;
            set("resolveProgramContexts", js.boolean(true))?;
        }
        if !js.is_undefined(&lifecycle) {
            set(
                "lifecycle",
                js.record_static(&[
                    ("conversationId", js.get_static(ids, "conversationId")?),
                    ("instructions", self.plan("instructions")?),
                ])?,
            )?;
        }
        if js.truthy(&self.plan("structured")?) {
            set("structuredOutput", js.boolean(true))?;
        }
        set("requestLimit", js.get_static(catalog_host, "limit")?)?;
        let on = |fact| if fact { js.boolean(true) } else { js.undefined() };
        let flags = request_facts::tool_flags(js, [&self.options, &self.options])?;
        js.extend(&command, &flags.map(|(name, fact)| (name, on(fact))))?;

        Ok(command)
    }
    pub(super) fn trace(
        &self,
        command: &J::Value,
        inline: bool,
        [system, forced, schemas]: [J::Value; 3],
    ) -> JsResult<J, ()> {
        let js = self.js;
        let surface = if inline {
            js.string("agent-inline")
        } else {
            js.undefined()
        };
        let trace = js.get_static(&self.options, "trace")?;
        let agent = js.opt_get_static(&trace, "agentId")?;
        let agent = if js.nullish(&agent) { js.string("agent") } else { agent };
        js.set_static(
            command,
            "traceDetails",
            &self.call(
                "turnTrace",
                &[self.options.clone(), system, forced, schemas, surface, agent],
            )?,
        )?;
        Ok(())
    }
}
