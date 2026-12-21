use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn registered(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let extra = js.get(&js.get(owner, "options")?, "tools")?;
        let source = self.field(owner, "catalog")?;
        let tools = if js.equal(&source, &js.string("effective")) {
            let catalog = js.call(owner, "effectiveCatalog", &[])?;
            let table = self.h("registryTable", std::slice::from_ref(&catalog))?;
            if js.truthy(&catalog) && !js.truthy(&table) {
                return self.fail("catalog");
            }
            if js.truthy(&table) {
                js.call(&js.global_value("Array")?, "from", &[js.call(&table, "values", &[])?])?
            } else {
                js.array(&[])?
            }
        } else {
            let tools = js.get(&js.get(owner, "definition")?, "tools")?;
            if js.equal(&source, &js.string("extended")) {
                js.call(&tools, "concat", &[extra])?
            } else {
                tools
            }
        };
        self.h(
            "runSpillReader",
            &[tools, js.get(&js.get(owner, "options")?, "spillStore")?],
        )
    }
    pub(super) fn skills(&self, owner: &J::Value, tools: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&self.field(owner, "skillControls")?) {
            return Ok(js.undefined());
        }
        let mut names = Vec::new();
        for tool in js.elements(tools)? {
            names.push(
                if js.truthy(&self.h("isGeneratedControl", std::slice::from_ref(&tool))?) {
                    js.get(&tool, "name")?
                } else {
                    js.null()
                },
            );
        }
        js.array(&names)
    }
    pub(super) fn select(&self, slots: J::Value, tools: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&slots) {
            return Ok(tools.clone());
        }
        let mut selected = Vec::new();
        for key in js.elements(&slots)? {
            let tool = js.call(&js.global_value("Reflect")?, "get", &[tools.clone(), key])?;
            if !js.truthy(&tool) {
                return self.fail("toolSlot");
            }
            selected.push(tool);
        }
        js.array(&selected)
    }
    pub(super) fn capture(&self, owner: &J::Value, restored: J::Value) -> JsResult<J> {
        let js = self.js;
        let tools = self.registered(owner)?;
        let inputs = self.h("sessionInputs", &[js.get(owner, "options")?])?;
        let hooks = js.get(&inputs, "lifecycleHooks")?;
        let lifecycle = if js.is_undefined(&hooks) {
            js.undefined()
        } else {
            self.h("captureLifecycle", &[hooks])?
        };
        let options = js.record(&[("lifecycle", lifecycle.clone())])?;
        js.spread(&options, restored)?;
        let config = self.h(
            "sessionConfig",
            &[
                owner.clone(),
                tools.clone(),
                js.get(&self.host, "ownedSessionBroker")?,
                js.get(&self.host, "maintenanceConfig")?,
                js.get(&self.host, "managedSkills")?,
                options,
            ],
        )?;
        js.record(&[("tools", tools), ("lifecycle", lifecycle), ("configuration", config)])
    }
    pub(super) fn project(&self, tools: &J::Value) -> JsResult<J> {
        self.js.call(tools, "map", &[self.js.get(&self.host, "toolSchema")?])
    }
    pub(super) fn combine(&self, order: &J::Value, groups: &[(&str, J::Value)]) -> JsResult<J> {
        let js = self.js;
        let mut result = Vec::new();
        for key in js.elements(order)? {
            if let Some((_, items)) = groups.iter().find(|(name, _)| js.equal(&key, &js.string(name))) {
                result.extend(js.elements(items)?);
            }
        }
        js.array(&result)
    }
    fn callable_schemas(&self, tools: &J::Value, schemas: &mut Vec<J::Value>) -> JsResult<J, ()> {
        for tool in self.js.elements(tools)? {
            schemas.push(self.h("toolSchema", &[tool])?);
        }
        Ok(())
    }
    pub(super) fn surface(&self, owner: &J::Value, tools: &J::Value, native: J::Value) -> JsResult<J> {
        let js = self.js;
        let native = if js.is_undefined(&native) {
            js.get(&js.get(owner, "definition")?, "nativeTools")?
        } else {
            native
        };
        let profile = self.profile(owner)?;
        let surface = js.get(&profile, "surface")?;
        let interactive = js.get(&profile, "interactive")?;
        let mut schemas = Vec::new();
        let mut count = 0;
        for section in js.elements(&js.get(&surface, "schemas")?)? {
            match js.text(&section).as_deref() {
                Some("callable") => self.callable_schemas(tools, &mut schemas)?,
                Some("selfCheck") => schemas.push(self.h("selfCheckSchema", &[])?),
                Some("clarification") => {
                    schemas.push(self.h("clarificationSchema", std::slice::from_ref(&interactive))?)
                }
                _ => {}
            }
            if js.equal(&section, &js.get(&surface, "runtimeAfter")?) {
                count = u32::try_from(schemas.len()).map_err(|_| js.error("RangeError", "Invalid array length"))?;
            }
        }
        let callable = js.array(&schemas)?;
        let mut model = Vec::new();
        for group in js.elements(&js.get(&surface, "model")?)? {
            match js.text(&group).as_deref() {
                Some("schemas") => model.extend_from_slice(&schemas),
                Some("native") => model.extend(js.elements(&native)?),
                _ => {}
            }
        }
        js.record(&[
            ("schemas", callable),
            ("staticSchemaCount", js.number(f64::from(count))),
            ("modelTools", js.array(&model)?),
        ])
    }
}
