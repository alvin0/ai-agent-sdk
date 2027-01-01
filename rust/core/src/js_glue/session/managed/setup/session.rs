use super::{Js, JsResult, Prepared, Setup, hooks};

impl<J: Js> Setup<J> {
    fn layers(&self, order: J::Value, fields: &[(&str, J::Value)]) -> JsResult<J> {
        let js = self.live.team.js;
        let mut sources = Vec::new();
        for key in js.elements(&order)? {
            let name = js.text(&key);
            let value = fields
                .iter()
                .find(|(k, _)| Some(*k) == name.as_deref())
                .ok_or_else(|| js.error("TypeError", "Unknown worker option layer"))?;
            sources.push(value.1.clone());
        }
        self.live.host("copyLayers", &sources)
    }
    pub(super) fn configure(&mut self, cmd: &J::Value, choice: &J::Value, inputs: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.live.team.js;
        let mut chosen = Vec::new();
        for index in js.elements(&js.get_static(choice, "indices")?)? {
            chosen.push(js.call_static(&js.global_value("Reflect")?, "get", &[inputs.1.clone(), index])?);
        }
        let factory = js.call_static(&js.global_value("Object")?, "fromEntries", &[js.array(&chosen)?])?;
        let config = self.layers(
            js.get_static(choice, "layers")?,
            &[("base", self.get("base")?), ("factory", factory)],
        )?;
        self.unique_tools(&config)?;
        let definition = if js.equal(&js.get_static(choice, "identity")?, &js.string("member")) {
            self.live
                .host("cloneAgent", &[self.get("lead")?, js.get_static(cmd, "definition")?])?
        } else {
            inputs.0
        };
        let local = js.get_static(&config, "lifecycleHooks")?;
        let hooks = hooks::member_hooks(js, &self.get("hooks")?, [self.get("lifecycleHooks")?, local])?;
        let registry = js.record_static(&[("registry", self.get("registry")?)])?;
        let options = self.layers(
            js.get_static(choice, "session")?,
            &[("options", config.clone()), ("hooks", hooks), ("registry", registry)],
        )?;
        let agent = self.construct_worker(&definition, hooks::turn_hooks(js, options, false)?, choice)?;
        let catalog = self.live.host("captureWorkerSession", std::slice::from_ref(&agent))?;
        self.live
            .bind_stores(&agent, &js.get_static(&catalog, "configuration")?)?;
        let inheritance = if js.equal(&js.get_static(choice, "access")?, &js.string("inherit")) {
            js.invoke(&self.get("guards")?, &js.undefined(), &[config])?
        } else {
            js.undefined()
        };
        let conversation = js.get_static(&agent, "conversationId")?;
        self.prepared = Some(Prepared {
            agent,
            catalog: catalog.clone(),
        });
        let outcome = js.record_static(&[
            ("kind", js.get_static(choice, "configured")?),
            ("config", js.get_static(&catalog, "configuration")?),
            ("agentId", js.get_static(&definition, "id")?),
            ("conversationId", conversation),
        ])?;
        if !js.is_undefined(&inheritance) {
            js.extend(&outcome, &[("inheritance", inheritance.clone())])?;
        }
        Ok(outcome)
    }
    fn unique_tools(&self, config: &J::Value) -> JsResult<J, ()> {
        let js = self.live.team.js;
        let tools = js.get_static(config, "tools")?;
        if !js.is_array(&tools)? {
            return Ok(());
        }
        let tools = js.elements(&tools)?;
        let count = tools.len();
        let named = tools
            .into_iter()
            .map(|tool| js.get_static(&tool, "name").map(|name| (name, tool)))
            .collect::<Result<Vec<_>, _>>()?;
        let unique = crate::team::factory::worker_tools(named, |a, b| js.equal(a, b));
        if unique.len() == count {
            return Ok(());
        }
        js.set_static(config, "tools", &js.array(&unique)?)
    }
    pub(super) fn worker_base(&self, key: &'static str) -> JsResult<J> {
        let base = self.get(key)?;
        let omit = self.live.team.js.elements(&self.get("omit")?)?;
        if omit.is_empty() {
            return Ok(base);
        }
        self.copy_without(&base, omit)
    }
    fn copy_without(&self, source: &J::Value, omit: Vec<J::Value>) -> JsResult<J> {
        let js = self.live.team.js;
        let base = self.live.host("copyLayers", std::slice::from_ref(source))?;
        for key in omit {
            js.call_static(&js.global_value("Reflect")?, "deleteProperty", &[base.clone(), key])?;
        }
        Ok(base)
    }

    fn construct_worker(&self, definition: &J::Value, options: J::Value, choice: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let constructor = js.get_static(&self.live.team.host, "AgentSession")?;
        if js.equal(&js.get_static(choice, "definition")?, &js.string("reuse")) {
            return js.construct(&constructor, &[definition.clone(), options]);
        }
        let base = if js.truthy(&js.get_static(choice, "copy")?) {
            self.copy_without(definition, js.elements(&js.get_static(choice, "omit")?)?)?
        } else {
            definition.clone()
        };
        let patch = self.live.host(
            "copyLayers",
            &[
                js.record_static(&[("id", js.get_static(definition, "id")?)])?,
                js.get_static(choice, "patch")?,
            ],
        )?;
        let worker = self.live.host("cloneAgent", &[base, patch])?;
        let constructing = js.get_static(&self.live.team.host, "constructingWorkers")?;
        js.call_static(&constructing, "set", &[options.clone(), worker.clone()])?;
        let result = js.construct(&constructor, &[worker, options.clone()]);
        js.call_static(&constructing, "delete", &[options])?;
        result
    }
}
