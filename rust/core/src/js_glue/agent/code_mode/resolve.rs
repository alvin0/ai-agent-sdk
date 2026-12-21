use super::{CodeMode, Js, JsResult, overlay};
use crate::tool::grant;

impl<J: Js> CodeMode<'_, J> {
    pub(super) fn bind(&self, runtime: J::Value, config: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&config) {
            return Ok(config);
        }
        let config = if js.equal(&config, &js.boolean(true)) {
            js.object()?
        } else {
            config
        };
        let provider = js.get(&config, "provider")?;
        let provider = if js.nullish(&provider) { runtime } else { provider };
        if !js.truthy(&provider) {
            let error = js.new_instance("TypeError", &[js.string("Code mode requires an executor provider")])?;
            js.set(&error, "code", &js.string("CODE_MODE_EXECUTOR_MISSING"))?;
            return Err(js.throw(error));
        }
        self.freeze(overlay(js, config, &[("provider", provider)])?)
    }

    pub(super) fn resolve(
        &self,
        runtime: J::Value,
        config: J::Value,
        (session, catalog): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let base = self.bind(runtime, config)?;
        if js.equal(&session, &js.boolean(false)) {
            return Ok(js.undefined());
        }
        if js.is_undefined(&base) {
            return if js.is_undefined(&session) {
                Ok(base)
            } else {
                Err(self.error("Session cannot enable code mode"))
            };
        }
        let name = js.get(&base, "toolName")?;
        let name = if js.nullish(&name) { js.string("run_code") } else { name };
        if js.truthy(&js.call(&js.get(&catalog, "names")?, "includes", std::slice::from_ref(&name))?) {
            return self.named_error("Code mode tool name already exists: ", name);
        }
        let grant = self.narrower_grant(&name, &base, (&session, &catalog))?;
        let provider = js.get(&base, "provider")?;
        let limits = overlay(js, js.get(&provider, "limits")?, &[])?;
        js.spread(&limits, js.get(&base, "limits")?)?;
        let limits = self.narrow_limits(limits, js.opt_get(&session, "limits")?)?;
        let tool = js.call(
            &provider,
            "createTool",
            &[js.record(&[("name", name.clone()), ("limits", limits)])?],
        )?;
        if !js.equal(&js.get(&tool, "name")?, &name) {
            return Err(self.error("Code mode provider returned the wrong tool name"));
        }
        js.record(&[("tool", tool), ("grant", grant)])
    }

    fn narrow_limits(&self, base: J::Value, overrides: J::Value) -> JsResult<J> {
        let js = self.js;
        let object = js.global_value("Object")?;
        let overrides = if js.is_undefined(&overrides) {
            js.object()?
        } else {
            overrides
        };
        let entries = js.call(&object, "entries", std::slice::from_ref(&overrides))?;
        let reflect = js.global_value("Reflect")?;
        for entry in js.elements(&entries)? {
            let key = js.get(&entry, "0")?;
            let own = js.call(&object, "hasOwn", &[base.clone(), key.clone()])?;
            if !js.truthy(&own) {
                return self.named_error("Session widens code mode limit ", key);
            }
            let allowed = js.call(&reflect, "get", &[base.clone(), key.clone()])?;
            if js.numeric(&js.get(&entry, "1")?) > js.numeric(&allowed) {
                return self.named_error("Session widens code mode limit ", key);
            }
        }
        js.spread(&base, overrides)?;
        self.freeze(base)
    }

    fn narrower_grant(
        &self,
        tool: &J::Value,
        base: &J::Value,
        (session, catalog): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let defaults = js.get(catalog, "defaults")?;
        let role = js.get(catalog, "role")?;
        let allowed = js.get(base, "allow")?;
        let allowed = if js.nullish(&allowed) {
            self.hook("inheritedAllow", &[defaults])?
        } else {
            allowed
        };
        let allow = js.opt_get(session, "allow")?;
        let allow = if js.nullish(&allow) { allowed.clone() } else { allow };
        let cap = js.get(base, "maxCalls")?;
        let cap = if js.nullish(&cap) {
            js.number(self.max_calls()?)
        } else {
            cap
        };
        let calls = js.opt_get(session, "maxCalls")?;
        let calls = if js.nullish(&calls) { cap.clone() } else { calls };
        let exposure = js.opt_get(session, "exposure")?;
        let exposure = if js.nullish(&exposure) {
            self.default_exposure(base)?
        } else {
            exposure
        };
        self.check_access(base, (&allow, &allowed), (&calls, &cap, &exposure))?;
        let mut constraints = Vec::new();
        if js.truthy(&js.opt_get(session, "allow")?) {
            constraints.push(allowed.clone());
        }
        if js.truthy(&role) {
            constraints.push(role);
        }
        let hidden = if js.equal(&self.default_exposure(base)?, &js.string("code-only")) {
            allowed
        } else {
            js.undefined()
        };
        let grant = js.record(&[
            ("tool", tool.clone()),
            ("allow", allow),
            ("maxCalls", calls),
            ("exposure", exposure),
        ])?;
        let reflect = js.global_value("Reflect")?;
        js.call(
            &reflect,
            "set",
            &[grant.clone(), js.get(self.hooks, "inheritedHidden")?, hidden],
        )?;
        let scope = self.freeze(js.array(&constraints)?)?;
        js.call(
            &reflect,
            "set",
            &[grant.clone(), js.get(self.hooks, "grantConstraints")?, scope],
        )?;
        let grant = self.freeze(grant)?;
        self.hook("captureProgramGrants", &[js.array(std::slice::from_ref(&grant))?])?;
        Ok(grant)
    }

    fn check_access(
        &self,
        base: &J::Value,
        (allow, allowed): (&J::Value, &J::Value),
        (calls, cap, exposure): (&J::Value, &J::Value, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let test_allow = allowed.clone();
        let may_narrow = js.get(self.hooks, "mayNarrow")?;
        let denied = js.function(move |[entry, _, _]| {
            let admitted = js.invoke(&may_narrow, &js.undefined(), &[entry, test_allow.clone()])?;
            Ok(js.boolean(!js.truthy(&admitted)))
        })?;
        let outside = js.truthy(&js.call(allow, "some", &[denied])?);
        let both = js.equal(exposure, &js.string("both"));
        let widens = both && js.equal(&self.default_exposure(base)?, &js.string("code-only"));
        if !grant::code_mode_access(outside, js.numeric(calls), js.numeric(cap), widens) {
            return Err(self.error("Session widens code mode access"));
        }
        Ok(())
    }

    fn default_exposure(&self, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.get(base, "exposure")?;
        Ok(if js.nullish(&value) {
            js.string("code-only")
        } else {
            value
        })
    }
}
