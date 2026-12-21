mod stage;

use super::{Js, JsResult, Type};
use crate::runtime::dispatch_policy;
use serde_json::{Value, json};
use std::cell::Cell;

use crate::leaf::error_codes::PLUGIN_CLEANUP_FAILED as CLEANUP;
use crate::leaf::error_codes::PLUGIN_INSTALL_FAILED as INSTALL;

pub(super) fn install<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let plugin = js.get(args, "0")?;
    let host = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let candidate = js.opt_get(&plugin, "id")?;
    let id = if js.type_of(&candidate) == Type::String {
        js.get(&plugin, "id")?
    } else {
        js.string("")
    };
    let owner = Plugin { js, id, host, hooks };
    owner.install(plugin)
}

struct Prepared<J: Js> {
    registrations: Vec<J::Value>,
    routes: J::Value,
}

struct Plugin<J: Js> {
    js: J,
    id: J::Value,
    host: J::Value,
    hooks: J::Value,
}

impl<J: Js> Plugin<J> {
    fn install(&self, plugin: J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = self.validate(&plugin)?;
        let mut stage = js.undefined();
        let mut cleanup = js.undefined();
        let mut prepared = None;
        let mut installed = js.undefined();
        policy(js, "installPlugin", |effect, cause| match effect {
            "stage" => {
                stage = self.stage(owner.clone())?;
                Ok(())
            }
            "setup" => {
                cleanup = self.setup(&plugin, &stage)?;
                Ok(())
            }
            "prepare" => {
                prepared = Some(self.prepare(&stage, &owner)?);
                Ok(())
            }
            "commit" => {
                let prepared = prepared
                    .take()
                    .ok_or_else(|| js.error("Error", "Missing plugin preparation"))?;
                installed = self.commit(&stage, prepared, &cleanup)?;
                Ok(())
            }
            "notify" => self.notify(),
            "rollback" => {
                let cleanup_failure = cleanup_failure(js, &cleanup)?;
                let failure = self.message(" commit validation failed")?;
                Err(self.wrap(failure, cause, cleanup_failure)?)
            }
            _ => Err(js.error("Error", "Unexpected plugin installation effect")),
        })?;
        self.disposer(installed)
    }

    fn validate(&self, plugin: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !has_trimmed_value(js, &self.id, true)? {
            return Err(self.wrap(js.string("plugin id must be a non-empty trimmed string"), None, None)?);
        }
        if js.truthy(&js.call(&self.host("plugins")?, "has", std::slice::from_ref(&self.id))?) {
            return Err(self.wrap(self.message(" is already installed")?, None, None)?);
        }
        if js.type_of(&js.get(plugin, "displayName")?) != Type::String
            || !has_trimmed_value(js, &js.get(plugin, "displayName")?, false)?
        {
            return Err(self.wrap(self.message(" displayName must be non-empty")?, None, None)?);
        }
        if js.type_of(&js.get(plugin, "setup")?) != Type::Function {
            return Err(self.wrap(self.message(" setup must be a function")?, None, None)?);
        }
        let family = js.get(plugin, "family")?;
        let family = if js.nullish(&family) { self.id.clone() } else { family };
        if js.type_of(&family) != Type::String || !has_trimmed_value(js, &family, true)? {
            return Err(self.wrap(self.message(" family must be a non-empty trimmed string")?, None, None)?);
        }
        let owner = js.record(&[("pluginId", self.id.clone()), ("family", family)])?;
        js.call(&js.global_value("Object")?, "freeze", &[owner])
    }

    fn setup(&self, plugin: &J::Value, stage: &J::Value) -> JsResult<J> {
        let js = self.js;
        let result = (|| {
            let result = js.call(plugin, "setup", &[js.get(stage, "registrar")?])?;
            if contain_thenable(js, &result)? {
                return Err(self.wrap(self.message(" setup must be synchronous")?, None, None)?);
            }
            if !matches!(js.type_of(&result), Type::Undefined | Type::Function) {
                let message = self.message(" setup must be synchronous and return void or cleanup")?;
                return Err(self.wrap(message, None, None)?);
            }
            Ok(result)
        })();
        js.set(stage, "staging", &js.boolean(false))?;
        result.or_else(|error| {
            let error = js.caught(error)?;
            if js.is_instance(&error, &js.get(&self.hooks, "PluginError")?)?
                && js.equal(&js.get(&error, "code")?, &js.string(INSTALL))
            {
                Err(js.throw(error))
            } else {
                Err(self.wrap(self.message(" setup failed")?, Some(error), None)?)
            }
        })
    }

    fn prepare(&self, stage: &J::Value, owner: &J::Value) -> JsResult<J, Prepared<J>> {
        let js = self.js;
        let mut registrations = Vec::new();
        let names = js.new_instance("Set", &[])?;
        for item in js.elements(&js.get(stage, "adapters")?)? {
            if !js.truthy(&js.get(&item, "active")?) {
                continue;
            }
            let routes = js.get(&item, "routes")?;
            for route in js.elements(&routes)? {
                self.assert_unique(&names, &route)?;
                js.call(&names, "add", &[route])?;
            }
            registrations.extend(js.elements(&self.prepare_routes(&routes, js.get(&item, "adapter")?, owner)?)?);
        }
        Ok(Prepared {
            registrations,
            routes: names,
        })
    }

    fn commit(&self, stage: &J::Value, prepared: Prepared<J>, cleanup: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut middleware = Vec::new();
        for item in js.elements(&js.get(stage, "middleware")?)? {
            if js.truthy(&js.get(&item, "active")?) {
                middleware.push(js.get(&item, "middleware")?);
            }
        }
        let adapters = self.host("adapters")?;
        for entry in &prepared.registrations {
            let id = js.get(&js.get(entry, "provider")?, "id")?;
            js.call(&adapters, "set", &[id, entry.clone()])?;
        }
        js.call(&self.host("middleware")?, "push", &middleware)?;
        let installed = js.record(&[
            ("routes", prepared.routes),
            ("registrations", js.array(&prepared.registrations)?),
            ("middleware", js.array(&middleware)?),
        ])?;
        if !js.is_undefined(cleanup) {
            js.set(&installed, "cleanup", cleanup)?;
        }
        js.call(&self.host("plugins")?, "set", &[self.id.clone(), installed.clone()])?;
        Ok(installed)
    }

    fn disposer(&self, installation: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[
            ("id", self.id.clone()),
            ("host", self.host.clone()),
            ("hooks", self.hooks.clone()),
            ("installation", installation),
        ])?;
        let done = Cell::new(false);
        let release = js.function(move |[state, _, _]| {
            if done.replace(true) {
                return Ok(js.undefined());
            }
            let installation = js.get(&state, "installation")?;
            let owner = Self {
                js,
                id: js.get(&state, "id")?,
                host: js.get(&state, "host")?,
                hooks: js.get(&state, "hooks")?,
            };
            // A retained disposer no longer owns the plugin once disposal starts.
            for key in ["installation", "host", "hooks"] {
                js.set(&state, key, &js.undefined())?;
            }
            policy(js, "uninstallPlugin", |effect, _| match effect {
                "remove" => owner.remove(&installation),
                "notify" => owner.notify(),
                "cleanup" => owner.cleanup(&installation),
                _ => Err(js.error("Error", "Unexpected plugin disposal effect")),
            })?;
            Ok(js.undefined())
        })?;
        let release = js.call(&release, "bind", &[js.undefined(), state])?;
        let descriptor = js.record(&[("value", self.id.clone()), ("enumerable", js.boolean(true))])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[release, js.string("pluginId"), descriptor],
        )
    }

    fn remove(&self, installed: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call(&self.host("plugins")?, "delete", std::slice::from_ref(&self.id))?;
        for entry in js.elements(&js.get(installed, "registrations")?)? {
            let id = js.get(&js.get(&entry, "provider")?, "id")?;
            let live = js.call(&self.host("adapters")?, "get", std::slice::from_ref(&id))?;
            if js.equal(&live, &entry) {
                js.call(&self.host("adapters")?, "delete", &[id])?;
            }
        }
        for middleware in js.elements(&js.get(installed, "middleware")?)?.into_iter().rev() {
            if js.is_undefined(&middleware) {
                continue;
            }
            let index = js.call(&self.host("middleware")?, "lastIndexOf", &[middleware])?;
            if js.numeric(&index).is_some_and(|index| index >= 0.0) {
                js.call(&self.host("middleware")?, "splice", &[index, js.number(1.0)])?;
            }
        }
        Ok(())
    }

    fn cleanup(&self, installed: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if let Some(failure) = cleanup_failure(js, &js.get(installed, "cleanup")?)? {
            let message = self.message(" cleanup failed")?;
            let cause = js.new_instance("AggregateError", &[js.array(&[failure])?, message.clone()])?;
            Err(self.error(message, CLEANUP, Some(cause))?)
        } else {
            Ok(())
        }
    }

    fn host(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.host, key)
    }

    fn notify(&self) -> JsResult<J, ()> {
        self.js.call(&self.host, "emitAdaptersUpdated", &[])?;
        Ok(())
    }

    fn message(&self, suffix: &str) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.string("plugin \""),
            "concat",
            &[self.id.clone(), js.string("\""), js.string(suffix)],
        )
    }

    fn wrap(&self, message: J::Value, cause: Option<J::Value>, cleanup: Option<J::Value>) -> JsResult<J, J::Error> {
        let js = self.js;
        let cause = cause.filter(|value| !js.is_undefined(value));
        let cause = match (cause, cleanup) {
            (Some(cause), Some(failure)) => {
                let message = js.call(
                    &js.string("plugin "),
                    "concat",
                    &[self.id.clone(), js.string(" install cleanup failed")],
                )?;
                Some(js.new_instance("AggregateError", &[js.array(&[cause, failure])?, message])?)
            }
            (cause, cleanup) => cause.or(cleanup),
        };
        self.error(message, INSTALL, cause)
    }

    fn error(&self, message: J::Value, code: &str, cause: Option<J::Value>) -> JsResult<J, J::Error> {
        let js = self.js;
        let options = cause.map_or_else(|| Ok(js.undefined()), |value| js.record(&[("cause", value)]))?;
        Ok(js.throw(js.construct(
            &js.get(&self.hooks, "PluginError")?,
            &[message, js.string(code), self.id.clone(), options],
        )?))
    }
}

fn has_trimmed_value<J: Js>(js: J, value: &J::Value, exact: bool) -> JsResult<J, bool> {
    let trim = js.call(value, "trim", &[])?;
    Ok(!js.equal(&js.get(&trim, "length")?, &js.number(0.0))
        && (!exact || js.equal(&js.call(value, "trim", &[])?, value)))
}

fn contain_thenable<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if !matches!(js.type_of(value), Type::Object | Type::Function) {
        return Ok(false);
    }
    let Ok(then) = js.get(value, "then") else {
        return Ok(true);
    };
    if js.type_of(&then) != Type::Function {
        return Ok(false);
    }
    let ignore = js.function(move |_| Ok(js.undefined()))?;
    let _ = js
        .global_value("Promise")
        .and_then(|constructor| js.call(&constructor, "resolve", std::slice::from_ref(value)))
        .and_then(|promise| js.call(&promise, "catch", &[ignore]));
    Ok(true)
}

fn cleanup_failure<J: Js>(js: J, cleanup: &J::Value) -> JsResult<J, Option<J::Value>> {
    if js.is_undefined(cleanup) {
        return Ok(None);
    }
    match js.invoke(cleanup, &js.undefined(), &[]) {
        Ok(result) if contain_thenable(js, &result)? => Ok(Some(
            js.new_instance("TypeError", &[js.string("plugin cleanup must be synchronous")])?,
        )),
        Ok(_) => Ok(None),
        Err(error) => Ok(Some(js.caught(error)?).filter(|value| !js.is_undefined(value))),
    }
}

fn policy<J: Js>(
    js: J,
    name: &str,
    mut effect: impl FnMut(&str, Option<J::Value>) -> JsResult<J, ()>,
) -> JsResult<J, ()> {
    let mut errors = Vec::new();
    let result = dispatch_policy(name, &Value::Null, &mut |kind, payload| {
        let original = payload
            .get("handle")
            .and_then(Value::as_u64)
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| errors.get_mut(id))
            .and_then(Option::take)
            .map(|error| js.caught(error))
            .transpose();
        let reply = original.and_then(|original| effect(kind, original));
        reply.map(|()| Value::Null).map_err(|error| {
            let id = errors.len();
            errors.push(Some(error));
            json!({ "handle": id })
        })
    });
    result.map(|_| ()).map_err(|fault| {
        fault
            .get("handle")
            .and_then(Value::as_u64)
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| errors.get_mut(id))
            .and_then(Option::take)
            .unwrap_or_else(|| {
                js.error(
                    "Error",
                    fault
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Plugin host effect failed"),
                )
            })
    })
}
