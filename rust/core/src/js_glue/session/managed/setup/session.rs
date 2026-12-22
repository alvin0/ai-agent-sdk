use super::{Js, JsResult, Prepared, Setup};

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
        let factory = self
            .live
            .host("selectedEntries", &[inputs.1, js.get(choice, "indices")?])?;
        let config = self.layers(
            js.get(choice, "layers")?,
            &[("base", self.get("base")?), ("factory", factory)],
        )?;
        let definition = if js.equal(&js.get(choice, "identity")?, &js.string("member")) {
            self.live
                .host("cloneAgent", &[self.get("lead")?, js.get(cmd, "definition")?])?
        } else {
            inputs.0
        };
        let hooks = self.live.host(
            "memberHooks",
            &[
                self.get("hooks")?,
                self.get("lifecycleHooks")?,
                js.get(&config, "lifecycleHooks")?,
            ],
        )?;
        let registry = js.record(&[("registry", self.get("registry")?)])?;
        let options = self.layers(
            js.get(choice, "session")?,
            &[("options", config.clone()), ("hooks", hooks), ("registry", registry)],
        )?;
        let agent = self.construct_worker(&definition, options, choice)?;
        let catalog = self.live.host("captureWorkerSession", std::slice::from_ref(&agent))?;
        let inheritance = if js.equal(&js.get(choice, "access")?, &js.string("inherit")) {
            js.invoke(&self.get("guards")?, &js.undefined(), &[config])?
        } else {
            js.undefined()
        };
        self.prepared = Some(Prepared {
            agent,
            catalog: catalog.clone(),
        });
        let outcome = js.record(&[
            ("kind", js.get(choice, "configured")?),
            ("config", js.get(&catalog, "configuration")?),
            ("agentId", js.get(&definition, "id")?),
        ])?;
        if !js.is_undefined(&inheritance) {
            js.define(&outcome, "inheritance", &inheritance)?;
        }
        Ok(outcome)
    }
    fn construct_worker(&self, definition: &J::Value, options: J::Value, choice: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let constructor = js.get(&self.live.team.host, "AgentSession")?;
        if js.equal(&js.get(choice, "definition")?, &js.string("reuse")) {
            return js.construct(&constructor, &[definition.clone(), options]);
        }
        let base = if js.truthy(&js.get(choice, "copy")?) {
            self.live.host("copyLayers", std::slice::from_ref(definition))?
        } else {
            definition.clone()
        };
        for key in js.elements(&js.get(choice, "omit")?)? {
            js.call(&js.global_value("Reflect")?, "deleteProperty", &[base.clone(), key])?;
        }
        let patch = self.live.host(
            "copyLayers",
            &[
                js.record(&[("id", js.get(definition, "id")?)])?,
                js.get(choice, "patch")?,
            ],
        )?;
        let worker = self.live.host("cloneAgent", &[base, patch])?;
        let constructing = js.get(&self.live.team.host, "constructingWorkers")?;
        js.call(&constructing, "set", &[options.clone(), worker.clone()])?;
        let result = js.construct(&constructor, &[worker, options.clone()]);
        js.call(&constructing, "delete", &[options])?;
        result
    }
}
