use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    fn profile_limits(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let limit = |key| js.opt_get(&js.get(options, "runtimeLimits")?, key);
        js.record(&[
            ("parallel", limit("maxParallelToolCalls")?),
            ("finalize", limit("finalizeSteps")?),
            ("total", limit("maxTotalTokens")?),
            ("turn", limit("maxTurnDurationMs")?),
            ("tool", limit("maxToolDurationMs")?),
            ("model", limit("modelTimeoutMs")?),
            ("spill", js.boolean(!js.is_undefined(&js.get(options, "spillStore")?))),
            ("overflow", limit("toolResultOverflow")?),
            ("persist", js.opt_get(&js.get(options, "imageRetention")?, "persist")?),
        ])
    }
    pub(super) fn profile_facts(&self, definition: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let original = self.map("managedOptions", "get", from_ref(options))?;
        let tools = js.get(options, "tools")?;
        let team = js.get(options, "team")?;
        let limits = js.get(options, "eventBufferLimits")?;
        let observation = js.get(options, "observation")?;
        let compaction = js.get(options, "compaction")?;
        let registry = if js.truthy(&original) {
            js.get(&original, "tools")?
        } else {
            tools.clone()
        };
        let present = |v: &J::Value| js.boolean(!js.is_undefined(v));
        let length = |k| js.get(&js.get(definition, k)?, "length");
        js.record(&[
            ("registryArray", js.boolean(js.is_array(&registry)?)),
            ("trace", present(&js.opt_get(&js.get(options, "trace")?, "traceId")?)),
            ("mode", js.get(definition, "mode")?),
            ("managed", present(&original)),
            ("broker", present(&js.get(options, "userInput")?)),
            ("skills", length("skills")?),
            ("addedSkills", js.opt_get(&js.get(options, "skills")?, "length")?),
            ("team", present(&team)),
            ("name", js.opt_get(&team, "name")?),
            ("role", js.opt_get(&team, "role")?),
            ("agentType", js.opt_get(&team, "agentType")?),
            (
                "code",
                js.boolean(js.truthy(&js.get(definition, "experimentalCodeMode")?)),
            ),
            (
                "sessionCode",
                js.boolean(js.truthy(&js.get(options, "experimentalCodeMode")?)),
            ),
            ("additional", present(&tools)),
            ("array", js.boolean(js.is_array(&tools)?)),
            ("turns", js.get(definition, "maxTurns")?),
            ("calls", js.get(definition, "maxToolCalls")?),
            ("limits", self.profile_limits(options)?),
            (
                "defaultDisabled",
                js.boolean(js.equal(&js.get(definition, "compaction")?, &js.boolean(false))),
            ),
            ("overridePolicy", present(&compaction)),
            ("disabled", js.boolean(js.equal(&compaction, &js.boolean(false)))),
            ("observation", present(&observation)),
            ("noop", js.boolean(js.equal(&observation, &js.get(&self.host, "noop")?))),
            ("around", self.h("aroundFlags", from_ref(options))?),
            ("retained", present(&js.get(options, "imageRetention")?)),
            ("native", length("nativeTools")?),
            ("agent", js.get(definition, "id")?),
            ("instructions", length("instructions")?),
            ("maxEvents", js.opt_get(&limits, "maxEvents")?),
            ("maxBytes", js.opt_get(&limits, "maxBytes")?),
            (
                "observerTimeout",
                js.opt_get(&js.get(options, "runtimeLimits")?, "observerTimeoutMs")?,
            ),
        ])
    }
    pub(super) fn capture_profile(&self, owner: &J::Value) -> JsResult<J> {
        self.profile_facts(&self.js.get(owner, "definition")?, &self.js.get(owner, "options")?)
    }
    fn save_profile(&self, owner: &J::Value, options: J::Value, value: J::Value) -> JsResult<J> {
        self.map(
            "profiles",
            "set",
            &[
                owner.clone(),
                self.js.record(&[("options", options), ("value", value)])?,
            ],
        )
    }
    pub(super) fn install_profile(&self, owner: &J::Value, opened: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.save_profile(owner, js.get(owner, "options")?, js.get(opened, "profile")?)?;
        if self.flag(opened, "managed")? {
            self.map("replacements", "set", &[owner.clone(), js.get(opened, "managed")?])?;
        }
        Ok(())
    }
    pub(super) fn replace_profile(&self, owner: &J::Value, original: J::Value) -> JsResult<J> {
        let js = self.js;
        self.map("managedOptions", "set", &[js.get(owner, "options")?, original])?;
        let profile = js.get(&self.map("profiles", "get", from_ref(owner))?, "value")?;
        let options = js.get(owner, "options")?;
        let value = js.object()?;
        js.spread(&value, profile)?;
        js.spread(&value, self.map("replacements", "get", from_ref(owner))?)?;
        self.save_profile(owner, options, value)?;
        self.map("replacements", "delete", from_ref(owner))
    }
    pub(super) fn resolve_profile(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(owner, "options")?;
        let installed = self.map("profiles", "get", from_ref(owner))?;
        if js.equal(&js.opt_get(&installed, "options")?, &options) {
            return js.get(&installed, "value");
        }
        let mut value = self.map("workerProfiles", "get", from_ref(&options))?;
        if js.nullish(&value) {
            value = self.h(
                "sessionBinding",
                &[js.record(&[("profile", self.capture_profile(owner)?)])?],
            )?;
        }
        self.save_profile(owner, options, value.clone())?;
        Ok(value)
    }
}
