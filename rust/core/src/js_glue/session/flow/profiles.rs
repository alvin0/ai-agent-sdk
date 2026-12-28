use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    fn profile_limits(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let limit = |key| js.opt_get_static(&js.get_static(options, "runtimeLimits")?, key);
        js.record_static(&[
            ("parallel", limit("maxParallelToolCalls")?),
            ("finalize", limit("finalizeSteps")?),
            ("total", limit("maxTotalTokens")?),
            ("turn", limit("maxTurnDurationMs")?),
            ("tool", limit("maxToolDurationMs")?),
            ("model", limit("modelTimeoutMs")?),
            ("spill", js.boolean(js.truthy(&js.get_static(options, "spillStore")?))),
            ("overflow", limit("toolResultOverflow")?),
        ])
    }
    pub(super) fn profile_facts(&self, definition: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let option = |key| js.get_static(options, key);
        let field = |key| js.get_static(definition, key);
        let original = self.map("managedOptions", "get", from_ref(options))?;
        let tools = option("tools")?;
        let team = option("team")?;
        let limits = option("eventBufferLimits")?;
        let observation = option("observation")?;
        let compaction = option("compaction")?;
        let code = option("experimentalCodeMode")?;
        let enabled = js.truthy(&field("experimentalCodeMode")?) && !js.equal(&code, &js.boolean(false));
        let registry = if js.truthy(&original) {
            js.get_static(&original, "tools")?
        } else {
            tools.clone()
        };
        let present = |v: &J::Value| js.boolean(!js.is_undefined(v));
        let given = |v: &J::Value| js.boolean(!js.nullish(v));
        let length = |k| js.get_static(&field(k)?, "length");
        js.record_static(&[
            ("registryArray", js.boolean(js.is_array(&registry)?)),
            ("trace", given(&js.opt_get_static(&option("trace")?, "traceId")?)),
            ("mode", field("mode")?),
            ("managed", present(&original)),
            ("broker", present(&option("userInput")?)),
            ("skills", length("skills")?),
            ("addedSkills", js.opt_get_static(&option("skills")?, "length")?),
            ("team", present(&team)),
            ("name", js.opt_get_static(&team, "name")?),
            ("role", js.opt_get_static(&team, "role")?),
            ("agentType", js.opt_get_static(&team, "agentType")?),
            ("code", js.boolean(enabled)),
            ("sessionCode", js.boolean(js.truthy(&code))),
            ("additional", present(&tools)),
            ("array", js.boolean(js.is_array(&tools)?)),
            ("turns", field("maxTurns")?),
            ("calls", field("maxToolCalls")?),
            ("limits", self.profile_limits(options)?),
            (
                "defaultDisabled",
                js.boolean(js.equal(&field("compaction")?, &js.boolean(false))),
            ),
            ("overridePolicy", present(&compaction)),
            ("disabled", js.boolean(js.equal(&compaction, &js.boolean(false)))),
            ("observation", present(&observation)),
            (
                "noop",
                js.boolean(js.equal(&observation, &js.get_static(&self.host, "noop")?)),
            ),
            ("retained", present(&option("imageRetention")?)),
            ("native", length("nativeTools")?),
            ("agent", field("id")?),
            ("instructions", length("instructions")?),
            ("maxEvents", js.opt_get_static(&limits, "maxEvents")?),
            ("maxBytes", js.opt_get_static(&limits, "maxBytes")?),
            (
                "observerTimeout",
                js.opt_get_static(&option("runtimeLimits")?, "observerTimeoutMs")?,
            ),
        ])
    }
    pub(super) fn capture_profile(&self, owner: &J::Value) -> JsResult<J> {
        self.profile_facts(
            &self.js.get_static(owner, "definition")?,
            &self.js.get_static(owner, "options")?,
        )
    }
    fn save_profile(&self, owner: &J::Value, options: J::Value, value: J::Value) -> JsResult<J> {
        self.map(
            "profiles",
            "set",
            &[
                owner.clone(),
                self.js.record_static(&[("options", options), ("value", value)])?,
            ],
        )
    }
    pub(super) fn install_profile(&self, owner: &J::Value, opened: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.save_profile(
            owner,
            js.get_static(owner, "options")?,
            js.get_static(opened, "profile")?,
        )?;
        if self.flag(opened, "managed")? {
            self.map(
                "replacements",
                "set",
                &[owner.clone(), js.get_static(opened, "managed")?],
            )?;
        }
        Ok(())
    }
    pub(super) fn replace_profile(&self, owner: &J::Value, original: J::Value, eager: J::Value) -> JsResult<J> {
        let js = self.js;
        self.map("managedOptions", "set", &[js.get_static(owner, "options")?, original])?;
        let profile = js.get_static(&self.map("profiles", "get", from_ref(owner))?, "value")?;
        let options = js.get_static(owner, "options")?;
        let replacement = self.map("replacements", "get", from_ref(owner))?;
        let tail = js.get_static(&js.get_static(&replacement, "bindings")?, "trailingSchemas")?;
        if js.type_of(&tail) == crate::js_glue::Type::Object {
            js.set_static(&tail, "eager", &eager)?;
        }
        let value = self.h("combine", &[profile, replacement])?;
        self.save_profile(owner, options, value)?;
        self.map("replacements", "delete", from_ref(owner))
    }
    pub(super) fn resolve_profile(&self, owner: &J::Value) -> JsResult<J> {
        self.installed_profile(owner, &self.js.get_static(&self.host, "installedProfile")?)
    }
    pub(super) fn installed_profile(&self, owner: &J::Value, find: &J::Value) -> JsResult<J> {
        let js = self.js;
        let installed = js.invoke(find, &js.undefined(), from_ref(owner))?;
        if !js.is_undefined(&installed) {
            return Ok(installed);
        }
        let options = js.get_static(owner, "options")?;
        let mut value = self.map("workerProfiles", "get", from_ref(&options))?;
        if js.nullish(&value) {
            value = self.h(
                "sessionBinding",
                &[js.record_static(&[("profile", self.capture_profile(owner)?)])?],
            )?;
        }
        self.save_profile(owner, options, value.clone())?;
        Ok(value)
    }
}
