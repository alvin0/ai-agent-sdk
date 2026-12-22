mod model;

use super::{Js, JsResult, overlay};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    match op.as_str() {
        "legacy" | "lean" => construct(js, first, hooks, op == "lean"),
        "lead" => guidance(js, &hooks, first, false),
        "modelLead" => guidance(js, &hooks, first, true),
        "strategy" => {
            let effect = bind_callback(js, &hooks, move |[hooks, _, _]| js.get(&hooks, "DELEGATION_STRATEGY"))?;
            policy(js, &hooks, "legacy.strategy", [js.record(&[("mode", first)])?, effect])
        }
        "roles" => {
            let roles = js.call(&js.global_value("Array")?, "from", &[first])?;
            policy(js, &hooks, "legacy.role", [roles, js.undefined()])
        }
        "parse" => model::parse(js, &hooks, [first, js.get(&args, "2")?, js.get(&args, "3")?]),
        "facts" => facts(js, &first),
        _ => Err(js.error("TypeError", "Unknown managed control command")),
    }
}

fn policy<J: Js>(js: J, hooks: &J::Value, op: &str, [input, effect]: [J::Value; 2]) -> JsResult<J> {
    js.call(hooks, "policy", &[js.string(op), input, effect])
}

fn facts<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    js.record(&[
        (
            "eager",
            js.boolean(js.equal(&js.get(options, "progressiveToolDisclosure")?, &js.boolean(false))),
        ),
        ("protected", protection(js, options)?),
    ])
}

fn protection<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    Ok(js.boolean(js.equal(&js.get(options, "allowModelWorkerCancellation")?, &js.boolean(false))))
}

fn guidance<J: Js>(js: J, hooks: &J::Value, options: J::Value, model: bool) -> JsResult<J> {
    let input = js.record(&[("mode", js.get(&options, "delegationMode")?)])?;
    if !model {
        js.define(
            &input,
            "collaboration",
            &js.boolean(js.truthy(&js.get(&options, "collaboration")?)),
        )?;
    }
    js.define(
        &input,
        "manual",
        &js.boolean(js.equal(&js.get(&options, "autoLeadCoordination")?, &js.boolean(false))),
    )?;
    let data = js.record(&[("hooks", hooks.clone()), ("options", options)])?;
    let effect = bind_callback(js, &data, move |[data, effect, _]| {
        let hooks = js.get(&data, "hooks")?;
        let options = js.get(&data, "options")?;
        if model {
            return model::guidance_effect(js, &hooks, options, &effect);
        }
        match js.text(&effect).as_deref() {
            Some("limit") => js.call(&hooks, "atManagedDepthLimit", &[options]),
            Some("runtime") => js.get(&hooks, "MANAGED_DELEGATION_RUNTIME"),
            _ => js.get(&hooks, "DELEGATION_STRATEGY"),
        }
    })?;
    policy(
        js,
        hooks,
        if model { "tools.lead" } else { "legacy.lead" },
        [input, effect],
    )
}

fn construct<J: Js>(js: J, host: J::Value, hooks: J::Value, lean: bool) -> JsResult<J> {
    let options = js.get(&host, "options")?;
    let facts = if lean {
        facts(js, &options)?
    } else {
        js.record(&[("protected", protection(js, &options)?)])?
    };
    let state = js.record(&[("host", host), ("hooks", hooks.clone()), ("facts", facts)])?;
    let tools = Controls { js, state, lean };
    let tools = js.array(&[tools.tool(false)?, tools.tool(true)?])?;
    let filtered = js.call(&hooks, "filterToolsByDepth", &[tools, options])?;
    if lean {
        Ok(filtered)
    } else {
        js.call(&js.global_value("Object")?, "freeze", &[filtered])
    }
}

struct Controls<J: Js> {
    js: J,
    state: J::Value,
    lean: bool,
}

impl<J: Js> Controls<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn host(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, key, args)
    }

    fn tool(&self, close: bool) -> JsResult<J> {
        let js = self.js;
        let operation = match (self.lean, close) {
            (true, true) => "tools.close",
            (true, false) => "tools.spawn",
            (false, true) => "legacy.close",
            (false, false) => "legacy.spawn",
        };
        let hooks = self.get("hooks")?;
        let input = if self.lean || close {
            self.get("facts")?
        } else {
            js.null()
        };
        let roles = if close {
            js.undefined()
        } else {
            bind_callback(js, &self.get("host")?, move |[host, _, _]| {
                js.call(&host, "roleSchema", &[])
            })?
        };
        let definition = policy(js, &hooks, operation, [input, roles])?;
        if self.lean {
            js.set(&definition, "render", &js.get(&hooks, "renderResult")?)?;
        }
        let parse = self.parser(&hooks, close)?;
        let lean = self.lean;
        let execute = bind_callback(js, &self.state, move |[state, args, context]| {
            let controls = Self { js, state, lean };
            if close {
                promise(js, |scope| controls.close(scope, args))
            } else {
                promise(js, |scope| controls.spawn(scope, args, context))
            }
        })?;
        js.set(&definition, "parse", &parse)?;
        js.set(&definition, "execute", &execute)?;
        let timeout = if close { "workerTimeoutMs" } else { "spawnTimeoutMs" };
        let host = self.get("host")?;
        if !js.is_undefined(&js.get(&host, timeout)?) {
            js.set(&definition, "timeoutMs", &js.get(&host, timeout)?)?;
        }
        if !close {
            js.set(
                &definition,
                "isConcurrencySafe",
                &js.function(move |_| Ok(js.boolean(true)))?,
            )?;
        }
        js.call(&hooks, "defineTool", &[definition])
    }

    fn parser(&self, hooks: &J::Value, close: bool) -> JsResult<J> {
        let js = self.js;
        if !close {
            return js.get(hooks, "parseSpawnTool");
        }
        if !self.lean {
            return js.get(hooks, "parseCloseTool");
        }
        bind_callback(js, hooks, move |[hooks, raw, _]| {
            model::parse(js, &hooks, [js.string("close_agent"), raw, js.undefined()])
        })
    }

    async fn spawn(self, scope: Scope<J>, args: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let worker = scope
            .wait_result(self.host("spawn", &[args, js.get(&context, "signal")?]))
            .await?;
        if !self.lean {
            return Ok(worker);
        }
        let facts = js.record(&[
            ("name", js.get(&worker, "name")?),
            ("status", js.get(&worker, "status")?),
            ("error", js.get(&worker, "error")?),
            ("guidance", self.host("spawnGuidance", &[])?),
        ])?;
        policy(js, &self.get("hooks")?, "tools.spawned", [facts, js.undefined()])
    }

    async fn close(self, scope: Scope<J>, args: J::Value) -> JsResult<J> {
        let js = self.js;
        let blocked = if self.lean {
            self.lean_close(&args)?
        } else {
            self.legacy_close(&args)?
        };
        if !js.nullish(&blocked) {
            return Ok(blocked);
        }
        let target = js.get(&args, if self.lean { "target" } else { "name" })?;
        let previous = scope
            .wait_result(self.host("closeWorker", std::slice::from_ref(&target)))
            .await?;
        if self.lean {
            js.record(&[("target", target), ("closed", js.boolean(true))])
        } else {
            js.record(&[
                ("worker", target),
                ("closed", js.boolean(true)),
                ("previousStatus", previous),
            ])
        }
    }

    fn lean_close(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let target = js.get(args, "target")?;
        let input = overlay(js, self.get("facts")?, &[("target", target.clone())])?;
        let data = js.record(&[("host", self.get("host")?), ("target", target)])?;
        let effect = bind_callback(js, &data, move |[data, effect, _]| {
            model::close_effect(js, &data, &effect)
        })?;
        policy(js, &self.get("hooks")?, "tools.closeRoute", [input, effect])
    }

    fn legacy_close(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let target = js.get(args, "name")?;
        let runtime = self.host("workerRuntime", std::slice::from_ref(&target))?;
        let input = js.record(&[
            ("worker", target),
            ("status", js.opt_get(&runtime, "status")?),
            ("cancelRunning", js.get(args, "cancelRunning")?),
            ("protected", js.get(&self.get("facts")?, "protected")?),
        ])?;
        let effect = bind_callback(js, &runtime, move |[runtime, _, _]| {
            js.get(&js.get(&runtime, "session")?, "isRunning")
        })?;
        policy(js, &self.get("hooks")?, "legacy.closeResult", [input, effect])
    }
}
