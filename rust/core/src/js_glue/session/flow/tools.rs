use super::{Flow, Js, JsResult};
use crate::js_glue::tool_flow::spill::with_reader;

impl<J: Js> Flow<J> {
    pub(super) fn registered(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let extra = js.get_static(&js.get_static(owner, "options")?, "tools")?;
        let source = self.field(owner, "catalog")?;
        let tools = if js.equal(&source, &js.string("effective")) {
            let catalog = js.call_static(owner, "effectiveCatalog", &[])?;
            let table = self.h("registryTable", std::slice::from_ref(&catalog))?;
            if js.truthy(&catalog) && !js.truthy(&table) {
                return self.fail("catalog");
            }
            if js.truthy(&table) {
                js.call_static(
                    &js.global_value("Array")?,
                    "from",
                    &[js.call_static(&table, "values", &[])?],
                )?
            } else {
                js.array(&[])?
            }
        } else {
            let tools = js.get_static(&js.get_static(owner, "definition")?, "tools")?;
            if js.equal(&source, &js.string("extended")) {
                js.call_static(&tools, "concat", &[extra])?
            } else {
                tools
            }
        };
        let store = js.get_static(&js.get_static(owner, "options")?, "spillStore")?;
        with_reader(js, &self.host, tools, store)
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
                    js.get_static(&tool, "name")?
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
            let tool = js.call_static(&js.global_value("Reflect")?, "get", &[tools.clone(), key])?;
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
        let inputs = self.session_inputs(&js.get_static(owner, "options")?)?;
        let hooks = js.get_static(&inputs, "lifecycleHooks")?;
        let lifecycle = if js.is_undefined(&hooks) {
            js.undefined()
        } else {
            self.h("captureLifecycle", &[hooks])?
        };
        let options = js.record_static(&[("lifecycle", lifecycle.clone())])?;
        if js.is_undefined(&restored) {
            let memory = js.get_static(&js.get_static(owner, "options")?, "memory")?;
            if !js.nullish(&memory) && !js.truthy(&self.h("callerMemory", std::slice::from_ref(&memory))?) {
                js.set_static(
                    &options,
                    "memory",
                    &js.call_static(&js.get_static(owner, "memory")?, "snapshot", &[])?,
                )?;
            }
        }
        js.spread(&options, restored)?;
        let config = self.h(
            "sessionConfig",
            &[
                owner.clone(),
                tools.clone(),
                js.get_static(&self.host, "ownedSessionBroker")?,
                js.get_static(&self.host, "maintenanceConfig")?,
                js.get_static(&self.host, "managedSkills")?,
                options,
            ],
        )?;
        let status = js.get_static(&inputs, "supported")?;
        if js.type_of(&status) == crate::js_glue::Type::Object && !js.nullish(&status) {
            js.set_static(&config, "usagePolicy", &js.undefined())?;
            js.set_static(&config, "ledgerLimits", &js.undefined())?;
        }
        js.record_static(&[
            ("tools", tools),
            ("lifecycle", lifecycle),
            ("configuration", config),
            ("status", status),
        ])
    }
    pub(super) fn project(&self, tools: &J::Value) -> JsResult<J> {
        self.js
            .call_static(tools, "map", &[self.js.get_static(&self.host, "toolSchema")?])
    }
    pub(super) fn surface(
        &self,
        owner: &J::Value,
        profile: &J::Value,
        (tools, native): (&J::Value, J::Value),
    ) -> JsResult<J, [J::Value; 3]> {
        let js = self.js;
        let native = if js.is_undefined(&native) {
            js.get_static(&js.get_static(owner, "definition")?, "nativeTools")?
        } else {
            native
        };
        let [surface, interactive] = js.read_slots(profile, ["surface", "interactive"])?;
        self.project_surface(surface, interactive, (tools, native))
    }
}
