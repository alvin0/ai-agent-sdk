use super::{CodeMode, Js, JsResult, overlay};
use crate::tool::grant::access::{self, ProgramExposure, Selection};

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
            let error = js.new_instance("TypeError", &[js.string(access::MISSING_PROVIDER)])?;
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
        let requested = (!js.is_undefined(&session)).then(|| !js.equal(&session, &js.boolean(false)));
        if !access::enabled(!js.is_undefined(&base), requested).map_err(|m| self.error(m))? {
            return Ok(js.undefined());
        }
        let name = js.get(&base, "toolName")?;
        let name = if js.nullish(&name) {
            js.string(crate::code_mode::DEFAULT_TOOL_NAME)
        } else {
            name
        };
        if js.truthy(&js.call(&js.get(&catalog, "names")?, "includes", std::slice::from_ref(&name))?) {
            return self.named_error(access::COLLISION, name);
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
            return Err(self.error(access::WRONG_NAME));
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
            let permitted = if js.truthy(&own) {
                let allowed = js.call(&reflect, "get", &[base.clone(), key.clone()])?;
                access::within(Some(js.numeric(&allowed)), js.numeric(&js.get(&entry, "1")?))
            } else {
                false
            };
            if !permitted {
                return self.named_error(access::WIDER_LIMIT, key);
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
        let selected = js.truthy(&js.opt_get(session, "allow")?);
        let inherited = self.default_exposure(base)?;
        let plan = Selection::resolve(
            allowed,
            (allow, selected),
            js.truthy(&role).then_some(role),
            self.exposure(&inherited),
        );
        self.capture(tool, plan, (calls, exposure))
    }

    fn capture(
        &self,
        tool: &J::Value,
        plan: Selection<J::Value>,
        (calls, exposure): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let hidden = plan.inherited_hidden.unwrap_or_else(|| js.undefined());
        let grant = js.record(&[
            ("tool", tool.clone()),
            ("allow", plan.allow),
            ("maxCalls", calls),
            ("exposure", exposure),
        ])?;
        let reflect = js.global_value("Reflect")?;
        js.call(
            &reflect,
            "set",
            &[grant.clone(), js.get(self.hooks, "inheritedHidden")?, hidden],
        )?;
        let scope = self.freeze(js.array(&plan.constraints)?)?;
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
        let requested = self.exposure(exposure);
        let inherited = if requested == ProgramExposure::Both {
            self.exposure(&self.default_exposure(base)?)
        } else {
            requested
        };
        requested
            .check(outside, (js.numeric(calls), js.numeric(cap)), inherited)
            .map_err(|m| self.error(m))
    }

    fn exposure(&self, value: &J::Value) -> ProgramExposure {
        self.js
            .text(value)
            .as_deref()
            .and_then(ProgramExposure::parse)
            .unwrap_or_default()
    }

    fn default_exposure(&self, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.get(base, "exposure")?;
        Ok(if js.nullish(&value) {
            js.string(ProgramExposure::default().name())
        } else {
            value
        })
    }
}
