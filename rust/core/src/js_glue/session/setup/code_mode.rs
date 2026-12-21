use super::join;
use crate::js_glue::{
    Js, JsResult, iterable,
    session::freeze,
    sync_policy::{overlay, run},
};
use serde_json::{Value, json};
use std::slice::from_ref;

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn configure<J: Js>(js: J, [definition, options, catalog, hooks]: [J::Value; 4]) -> JsResult<J> {
    let mut config = Setup {
        js,
        definition,
        catalog: catalog.clone(),
        registry: catalog,
        hooks,
        configured: options.clone(),
        options,
        base: js.undefined(),
        code: js.undefined(),
    };
    run(
        js,
        (crate::agent_definition::policy, "sessionCodeMode", &Value::Null),
        |kind, _| config.effect(kind),
    )?;
    js.record(&[("catalog", config.registry), ("options", config.configured)])
}

struct Setup<J: Js> {
    js: J,
    definition: J::Value,
    options: J::Value,
    catalog: J::Value,
    registry: J::Value,
    configured: J::Value,
    base: J::Value,
    code: J::Value,
    hooks: J::Value,
}

impl<J: Js> Setup<J> {
    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, name)?, &js.undefined(), args)
    }

    fn effect(&mut self, kind: &str) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "ordinary" => self.programs(js.get(&self.options, "experimentalPrograms")?)?,
            "ensureRegistry" => {
                if js.nullish(&self.registry) {
                    self.registry = js.construct(&js.get(&self.hooks, "ToolRegistry")?, &[])?;
                }
            }
            "duplicate" => return self.duplicate(),
            "toolName" => return crate::js_glue::sync_policy::text(js, js.get(&js.get(&self.code, "tool")?, "name")?),
            "programs" => {
                let grants = js.get(&self.options, "experimentalPrograms")?;
                let grants = if js.nullish(&grants) { js.array(&[])? } else { grants };
                self.programs(join(js, grants, js.array(&[js.get(&self.code, "grant")?])?)?)?;
            }
            "register" => {
                js.call(&self.registry, "register", &[js.get(&self.code, "tool")?])?;
            }
            _ => return self.capture(kind),
        }
        Ok(Value::Null)
    }

    fn capture(&mut self, kind: &str) -> JsResult<J, Value> {
        let js = self.js;
        let key = "experimentalCodeMode";
        match kind {
            "enabled" => {
                let option = js.get(&self.options, key)?;
                return Ok(json!(js.truthy(&if js.nullish(&option) {
                    js.get(&self.definition, key)?
                } else {
                    option
                })));
            }
            "hasBaseGrants" => {
                self.base = js.get(&self.definition, key)?;
                return Ok(json!(js.truthy(&self.base) && !js.equal(&self.base, &js.boolean(true))));
            }
            "validateBase" => {
                self.hook(
                    "validateNativeAllow",
                    &[js.get(&self.base, "allow")?, js.get(&self.definition, "nativeTools")?],
                )?;
            }
            "resolve" => {
                let scoped = self.hook("captureSessionCodeMode", &[js.get(&self.options, key)?])?;
                self.code = self.hook(
                    "resolveCodeMode",
                    &[js.undefined(), js.get(&self.definition, key)?, scoped, self.names()?],
                )?;
                return Ok(json!(!js.is_undefined(&self.code)));
            }
            _ => return Err(js.error("Error", "Unknown session code mode effect")),
        }
        Ok(Value::Null)
    }

    fn duplicate(&self) -> JsResult<J, Value> {
        let js = self.js;
        let name = || js.get(&js.get(&self.code, "tool")?, "name");
        if js.truthy(&js.call(&self.registry, "has", &[name()?])?) {
            return Ok(Value::Bool(true));
        }
        let code = self.code.clone();
        let (test, owner) = js.scoped_function(move |[tool, _, _]| {
            Ok(js.boolean(js.equal(&js.get(&tool, "name")?, &js.get(&js.get(&code, "tool")?, "name")?)))
        })?;
        let result = js.call(&js.get(&self.definition, "nativeTools")?, "some", &[test]);
        drop(owner);
        Ok(Value::Bool(js.truthy(&result?)))
    }

    fn programs(&mut self, grants: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.configured = if js.is_undefined(&grants) {
            self.options.clone()
        } else {
            let options = overlay(js, self.options.clone())?;
            js.set(
                &options,
                "experimentalPrograms",
                &self.hook("captureGrantList", &[grants])?,
            )?;
            freeze(js, options)?
        };
        Ok(())
    }

    fn names(&self) -> JsResult<J> {
        let js = self.js;
        let reflect = js.global_value("Reflect")?;
        let role = js.call(
            &reflect,
            "get",
            &[self.options.clone(), js.get(&self.hooks, "codeModeRoleTools")?],
        )?;
        let own = self.hook(
            "toolCatalog",
            &[js.get(&self.definition, "tools")?, js.get(&self.options, "tools")?],
        )?;
        let names = js.opt_call(&self.catalog, "names", &[])?;
        let names = if js.nullish(&names) { js.array(&[])? } else { names };
        let mut defaults = Vec::new();
        if !js.nullish(&own) {
            self.own_defaults(&own, &mut defaults)?;
        }
        let sources = js.call(
            &reflect,
            "get",
            &[self.options.clone(), js.get(&self.hooks, "codeModeSourceIds")?],
        )?;
        if !js.nullish(&sources) {
            let defaults_from_sources = js.call(&sources, "map", &[js.get(&self.hooks, "defaultSource")?])?;
            iterable::for_each(js, &defaults_from_sources, |name| {
                defaults.push(name);
                Ok(())
            })?;
        }
        let result = js.object()?;
        if js.truthy(&role) {
            js.set(&result, "role", &role)?;
        }
        js.set(&result, "names", &names)?;
        js.set(&result, "defaults", &js.array(&defaults)?)?;
        Ok(result)
    }
    fn own_defaults(&self, registry: &J::Value, defaults: &mut Vec<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let names = js.call(registry, "names", &[])?;
        iterable::for_each(js, &names, |name| {
            if !js.truthy(&self.hook("isTopLevelControl", from_ref(&name))?)
                && !js.truthy(&self.hook("isGeneratedControl", &[js.call(registry, "get", from_ref(&name))?])?)
            {
                defaults.push(name);
            }
            Ok(())
        })
    }
}
