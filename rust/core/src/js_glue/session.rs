pub(super) mod binding;
pub(super) mod call;
mod compactor;
mod construction;
pub(super) mod flow;
mod lifecycle;
pub(super) mod managed;
pub(super) mod options;
pub(super) mod run_options;
pub(super) mod setup;
mod snapshot;

use super::{Js, JsResult};
use crate::io::bridge::policy::Fault;
use serde_json::Value;

/// The system text of a request that must not use tools any more. JavaScript joins it, because the
/// text of the application can hold half an emoji.
pub(in crate::js_glue) fn without_tools<J: Js>(js: J, system: &J::Value) -> JsResult<J> {
    let text = js.string(&crate::agent_loop::content::forced(""));
    if js.truthy(system) {
        js.call_static(system, "concat", &[js.string("\n\n"), text])
    } else {
        Ok(text)
    }
}

/// The engine cannot read an option of a wrong type. Its caller gets the same
/// error on each target.
fn type_error<J: Js>(js: J, error: J::Error) -> J::Error {
    let refused = js
        .caught(error)
        .and_then(|cause| js.named_error("TypeError", js.get_static(&cause, "message")?));
    match refused {
        Ok(refused) => js.throw(refused),
        Err(error) => error,
    }
}

pub(super) fn factory<J: Js>(js: J, hooks: J::Value) -> JsResult<J> {
    // The host owns the live receiver and its forwarding accessors. Install
    // the Rust operation methods once, without a proxy trap per field.
    let prototype = js.get_static(&hooks, "sessionPrototype")?;
    methods(js, &prototype, &hooks)?;

    let resume = js.function(move |[args, _, _]| construction::resume(js, &hooks, &args))?;
    js.record_static(&[("prototype", prototype), ("resume", resume)])
}

const SESSION: &[&str] = &[
    "initialize",
    "restore",
    "snapshot",
    "inject",
    "observeRoundBoundary",
    "hasUnansweredInput",
    "lastOutcome",
    "whenIdle",
    "stream",
    "streamPending",
    "runDefinition",
    "effectiveCatalog",
    "combinedHooks",
    "callConfig",
    "systemInstructions",
    "drainInjections",
    "skillLookup",
    "activeConfig",
    "compactionHistory",
    "compactionSystem",
    "compactionMemory",
    "compactionTools",
    "compactionLifecycle",
    "configureCompactor",
    "createLedger",
    "openPending",
    "runtime",
    "historyLimits",
    "running",
];

fn methods<J: Js>(js: J, proto: &J::Value, hooks: &J::Value) -> JsResult<J, ()> {
    let names = [SESSION, lifecycle::METHODS].concat();
    let table = js.string(&names.join(","));
    let install = js.get_static(hooks, "installHandleMethods")?;
    let hooks = hooks.clone();
    let invoke = js.function(move |[slot, state, args]| {
        let index = usize::try_from(super::executor_codec::effect_id(js, &slot)?)
            .map_err(|_| js.error("TypeError", "Invalid session method slot"))?;
        let name = names
            .get(index)
            .ok_or_else(|| js.error("TypeError", "Unknown session method"))?;
        let host = Session {
            js,
            state,
            hooks: hooks.clone(),
        };
        if *name == "initialize" {
            construction::initialize(host, js.get_static(&args, "0")?, js.get_static(&args, "1")?)
        } else if index < SESSION.len() {
            host.dispatch(name, &args)
        } else {
            host.lifecycle_method(name, &args)
        }
    })?;
    js.invoke(&install, &js.undefined(), &[proto.clone(), table, invoke])?;
    Ok(())
}

fn method<J: Js>(js: J, callback: impl Fn(J::Value, J::Value) -> JsResult<J> + 'static) -> JsResult<J> {
    // A proxy's apply trap exposes the receiver and arguments. Binding the resulting
    // methods in JS keeps session/object cycles visible to the platform collector.
    let apply = js.function(move |[_, receiver, args]| callback(receiver, args))?;
    let trap = js.record_static(&[("apply", apply)])?;
    js.new_instance("Proxy", &[js.global_value("Object")?, trap])
}

pub(super) fn property<J: Js>(
    js: J,
    target: &J::Value,
    name: &str,
    (kind, value): (&str, J::Value),
) -> JsResult<J, ()> {
    let descriptor = js.record(&[(kind, value), ("configurable", js.boolean(true))])?;
    if kind == "value" {
        js.define(&descriptor, "writable", &js.boolean(true))?;
    }
    js.call_static(
        &js.global_value("Object")?,
        "defineProperty",
        &[target.clone(), js.string(name), descriptor],
    )?;
    Ok(())
}

pub(super) fn accessor<J: Js>(
    js: J,
    target: &J::Value,
    name: &str,
    read: impl Fn(J::Value) -> JsResult<J> + 'static,
) -> JsResult<J, ()> {
    property(
        js,
        target,
        name,
        ("get", method(js, move |receiver, _| read(receiver))?),
    )
}

pub(super) fn freeze<J: Js>(js: J, object: J::Value) -> JsResult<J> {
    js.freeze_object(object)
}

pub(super) fn bound<J: Js>(js: J, receiver: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    let function = js.get(receiver, key)?;
    let mut parameters = vec![receiver.clone()];
    parameters.extend_from_slice(args);
    js.call_static(&function, "bind", &parameters)
}

pub(super) fn policy<J: Js>(
    js: J,
    name: &str,
    input: &Value,
    mut dispatch: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, ()> {
    let mut errors = Vec::new();
    let outcome = crate::agent_definition::policy(name, input, &mut |kind, payload| {
        dispatch(kind, payload).map_err(|error| {
            let handle = u32::try_from(errors.len()).ok();
            errors.push(Some(error));
            Fault {
                handle,
                ..Fault::new("Error", "Session host effect failed")
            }
        })
    });
    match outcome {
        Ok(_) => Ok(()),
        Err(fault) => match fault
            .handle
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| errors.get_mut(id))
            .and_then(Option::take)
        {
            Some(error) => Err(error),
            None => Err(js.error(fault.name, &fault.message)),
        },
    }
}

struct Session<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
}

impl<J: Js> Clone for Session<J> {
    fn clone(&self) -> Self {
        Self {
            js: self.js,
            state: self.state.clone(),
            hooks: self.hooks.clone(),
        }
    }
}

impl<J: Js> Session<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, name)?, &js.undefined(), args)
    }

    fn construct(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.js.get(&self.hooks, name)?, args)
    }

    fn bind(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        bound(self.js, &self.state, name, args)
    }

    fn owner(&self) -> JsResult<J> {
        self.get("owner")
    }

    fn put(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.owner()?, key, value)
    }

    fn option(&self, field: &str) -> JsResult<J> {
        self.js.get(&self.get("options")?, field)
    }

    fn runtime(&self) -> JsResult<J> {
        self.hook("runtimeSessionConfiguration", &[self.owner()?])
    }

    fn spill_store(&self) -> JsResult<J> {
        let runtime = self.js.opt_get_static(&self.runtime()?, "spillStore")?;
        if self.js.nullish(&runtime) {
            self.option("spillStore")
        } else {
            Ok(runtime)
        }
    }

    fn default_options(&self, value: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&value) {
            self.js.object()
        } else {
            Ok(value)
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn dispatch(&self, name: &str, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let arg = |key| js.get(args, key);
        match name {
            "historyLimits" => self.option("historyLimits"),
            "running" => self.get("active"),
            "runtime" => self.runtime(),
            "restore" => self.restore(&arg("0")?),
            "snapshot" => self.snapshot(),
            "inject" => {
                js.call_static(&self.get("lifecycle")?, "assertOpen", &[])?;
                js.call_static(&self.input_state()?, "inject", &[arg("0")?])
            }
            "observeRoundBoundary" => js.call(&self.input_state()?, name, &[arg("0")?]),
            "drainInjections" | "hasUnansweredInput" | "lastOutcome" => js.call(&self.input_state()?, name, &[]),
            "whenIdle" => js.call(&self.idle_state()?, name, &[arg("0")?]),
            "stream" => js.call_static(
                &self.state,
                "openHandle",
                &[arg("0")?, self.default_options(arg("1")?)?],
            ),
            "streamPending" => self.open_pending(self.default_options(arg("0")?)?),
            "openPending" => self.open_pending(arg("0")?),
            "runDefinition" => self.hook(name, &[self.owner()?, arg("0")?, arg("1")?, self.spill_store()?]),
            "effectiveCatalog" => self.effective_catalog(),
            "combinedHooks" => self.hook("combinedSessionHooks", &[self.state.clone(), arg("0")?]),
            "callConfig" => self.hook(
                "sessionCallConfig",
                &[self.get("definition")?, self.runtime()?, arg("0")?],
            ),
            "systemInstructions" => self.system_instructions(arg("0")?),
            "skillLookup" => self.hook("sessionSkillLookup", &[self.state.clone(), arg("0")?]),
            _ => self.dispatch_compaction(name),
        }
    }

    fn open_pending(&self, options: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.state, "openHandle", &[self.js.undefined(), options])
    }

    fn system_instructions(&self, additional: J::Value) -> JsResult<J> {
        let input = self.js.record_static(&[
            ("definition", self.get("definition")?),
            ("skills", self.get("skillCatalog")?),
            ("team", self.option("team")?),
        ])?;
        self.hook("sessionSystemInstructions", &[input, additional])
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn restore(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.set_static(&self.get("lifecycle")?, "source", &js.string("resume"))?;
        let skills = js.get_static(&js.get_static(options, "snapshot")?, "skills")?;
        let activated = self.hook("captureResumedSkillActivations", &[skills, self.get("skillCatalog")?])?;
        self.set("pendingSkillActivations", &activated)?;
        Ok(js.undefined())
    }

    fn effective_catalog(&self) -> JsResult<J> {
        let js = self.js;
        let catalog = self.get("activeRuntimeCatalog")?;
        let catalog = if js.nullish(&catalog) {
            self.get("catalog")?
        } else {
            catalog
        };
        let team = self.option("team")?;
        let mut result = js.undefined();
        policy(js, "sessionCatalogLookup", &Value::Null, |step, _| {
            match step {
                "hasCatalog" => return Ok(Value::Bool(!js.is_undefined(&catalog))),
                "hasFilter" => {
                    let filter = js.opt_get_static(&js.opt_get_static(&team, "team")?, "filterCatalog")?;
                    return Ok(Value::Bool(!js.is_undefined(&filter)));
                }
                "filterCatalog" => {
                    result = self.filter_catalog(&team, catalog.clone())?;
                }
                _ => result = catalog.clone(),
            }
            Ok(Value::Null)
        })?;
        Ok(result)
    }

    fn filter_catalog(&self, team: &J::Value, catalog: J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = js.get_static(team, "team")?;
        let callback = js.get_static(&owner, "filterCatalog")?;
        let name = js.get_static(team, "name")?;
        let name = if js.nullish(&name) {
            js.get_static(&self.get("definition")?, "id")?
        } else {
            name
        };
        js.invoke(&callback, &owner, &[name, catalog])
    }
}
