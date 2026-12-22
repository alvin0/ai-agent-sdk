use super::{Js, JsResult, Surface, bind_callback, promise};
use crate::js_glue::agent::overlay;

impl<J: Js> Surface<J> {
    pub(super) fn tools(&self, sender: J::Value, access: J::Value) -> JsResult<J> {
        let js = self.js;
        let access = if js.is_undefined(&access) {
            js.string("full")
        } else {
            access
        };
        let options = js.get(&self.get("host")?, "options")?;
        let full = js.boolean(js.equal(&access, &js.string("full")));
        let facts = overlay(js, self.helper("toolFacts", &[options])?, &[("full", full)])?;
        let state = js.record(&[
            ("data", self.data.clone()),
            ("sender", sender),
            ("access", access),
            ("facts", facts.clone()),
        ])?;
        let names = self.policy("tools.list", facts, js.undefined())?;
        let mut tools = Vec::new();
        for name in js.elements(&names)? {
            let tool = Tool {
                surface: self.clone(),
                state: state.clone(),
            };
            let built = match js.text(&name).as_deref() {
                Some("send_input") => tool.define("send_input", "tools.send")?,
                Some("wait_agents") => tool.define("wait_agents", "tools.wait")?,
                _ => tool.result()?,
            };
            tools.push(self.helper("markControl", &[built])?);
        }
        js.array(&tools)
    }
}

impl<J: Js> Surface<J> {
    fn lookup(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        for member in js.elements(&self.team("members", &[])?)? {
            if js.equal(&js.get(&member, "name")?, &js.get(args, "target")?) {
                return js.record(&[("id", js.get(&member, "conversationId")?)]);
            }
        }
        Ok(js.undefined())
    }
}

struct Tool<J: Js> {
    surface: Surface<J>,
    state: J::Value,
}

impl<J: Js> Tool<J> {
    fn new(js: J, state: J::Value) -> JsResult<J, Self> {
        let data = js.get(&state, "data")?;
        Ok(Self {
            surface: Surface { js, data },
            state,
        })
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.surface.js.get(&self.state, key)
    }

    fn define(&self, name: &'static str, metadata: &str) -> JsResult<J> {
        let js = self.surface.js;
        let fields = self.surface.policy(metadata, self.get("facts")?, js.undefined())?;
        js.set(&fields, "render", &js.get(&self.surface.get("hooks")?, "renderResult")?)?;
        let parse = bind_callback(js, &self.state, move |[state, raw, _]| {
            Self::new(js, state)?.parse(name, raw)
        })?;
        let execute = bind_callback(js, &self.state, move |[state, args, ctx]| {
            Self::new(js, state)?.execute(name, args, ctx)
        })?;
        js.set(&fields, "parse", &parse)?;
        js.set(&fields, "execute", &execute)?;
        if name == "wait_agents" {
            js.set(
                &fields,
                "isConcurrencySafe",
                &js.function(move |_| Ok(js.boolean(true)))?,
            )?;
        }
        self.surface.helper("defineTool", &[fields])
    }

    fn parse(&self, name: &str, raw: J::Value) -> JsResult<J> {
        let js = self.surface.js;
        let sender = self.get("sender")?;
        let options = if name == "send_input" {
            js.record(&[("full", js.get(&self.get("facts")?, "full")?), ("sender", sender)])?
        } else {
            let targets = bind_callback(js, &self.state, move |[state, _, _]| Self::new(js, state)?.targets())?;
            js.record(&[("targets", targets)])?
        };
        self.surface.helper("parseModel", &[js.string(name), raw, options])
    }

    fn targets(&self) -> JsResult<J> {
        let js = self.surface.js;
        let sender = self.get("sender")?;
        let mut names = Vec::new();
        for member in js.elements(&self.surface.team("members", &[])?)? {
            if !js.equal(&js.get(&member, "name")?, &sender)
                && js.truthy(&self.surface.host("worker", &[js.get(&member, "name")?])?)
            {
                names.push(js.get(&member, "name")?);
            }
        }
        js.array(&names)
    }

    fn worker(&self) -> JsResult<J> {
        let js = self.surface.js;
        bind_callback(js, &self.surface.data, move |[data, _, name]| {
            let surface = Surface { js, data };
            Ok(js.boolean(!js.is_undefined(&surface.host("worker", &[name])?)))
        })
    }

    fn find(&self, tool_name: &str) -> JsResult<J> {
        let js = self.surface.js;
        let wait = if tool_name == "wait_agents" {
            self.surface.wait_callback()?
        } else {
            js.undefined()
        };
        let tools = self
            .surface
            .team("toolsFor", &[self.get("sender")?, self.get("access")?, wait])?;
        let matches = bind_callback(js, &js.string(tool_name), move |[name, tool, _]| {
            Ok(js.boolean(js.equal(&js.get(&tool, "name")?, &name)))
        })?;
        js.call(&tools, "find", &[matches])
    }

    fn execute(self, tool: &str, args: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.surface.js;
        if tool == "send_input" {
            return promise(js, |scope| self.send(scope, args, context));
        }
        promise(js, |scope| self.wait(scope, args, context))
    }

    async fn send(self, scope: crate::js_glue::promise::Scope<J>, args: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.surface.js;
        let target = js.get(&args, "target")?;
        let message = js.get(&args, "message")?;
        let interrupt = js.get(&args, "interrupt")?;
        let signal = js.get(&context, "signal")?;
        js.call(&signal, "throwIfAborted", &[])?;
        let route = self.surface.policy(
            "sendRoute",
            overlay(
                js,
                self.get("facts")?,
                &[("target", target.clone()), ("interrupt", interrupt.clone())],
            )?,
            self.worker()?,
        )?;
        let route = js.text(&route).unwrap_or_default();
        let result = js.record(&[
            ("target", target.clone()),
            ("accepted", js.boolean(route != "protected")),
        ])?;
        if route == "protected" {
            js.define(&result, "error", &js.string("The host protects unfinished work."))?;
            return Ok(result);
        }
        let sender = self.get("sender")?;
        let host = self.surface.get("host")?;
        if js.truthy(&js.get(&host, "peerSend")?) {
            let interrupt = if route == "worker" {
                interrupt
            } else {
                js.boolean(false)
            };
            let options = js.record(&[("signal", signal), ("interrupt", interrupt)])?;
            scope
                .wait_result(js.call(&host, "peerSend", &[sender, target, message, options]))
                .await?;
        } else if route == "worker" {
            js.call(
                &js.get(&host, "input")?,
                "enqueue",
                &[sender, target, message, interrupt],
            )?;
        } else {
            let request = js.record(&[
                ("from", sender),
                ("target", target),
                ("message", message),
                ("delivery", js.string("quiet")),
                ("signal", signal),
            ])?;
            scope.wait_result(self.surface.team("sendMessage", &[request])).await?;
        }
        Ok(result)
    }

    async fn wait(self, scope: crate::js_glue::promise::Scope<J>, args: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.surface.js;
        js.call(&js.get(&context, "signal")?, "throwIfAborted", &[])?;
        self.surface
            .policy("waitTargets", js.get(&args, "targets")?, self.worker()?)?;
        if !js.truthy(&js.get(&js.get(&args, "targets")?, "length")?) {
            return js.record(&[("results", js.array(&[])?), ("timed_out", js.boolean(false))]);
        }
        let tool = self.find("wait_agents")?;
        let waited = scope
            .wait_result(js.call(&tool, "execute", &[args.clone(), context]))
            .await;
        let waited = match waited {
            Ok(value) => value,
            Err(error) => {
                self.surface.host("resume", &[js.get(&args, "targets")?])?;
                return Err(error);
            }
        };
        let fields = overlay(js, waited.clone(), &[])?;
        js.set(
            &fields,
            "results",
            &self.surface.helper("modelResults", &[js.get(&waited, "results")?])?,
        )?;
        self.surface.policy("tools.waitResult", fields, js.undefined())
    }

    fn result(&self) -> JsResult<J> {
        let js = self.surface.js;
        let tool = self.find("get_agent_result")?;
        let fields = overlay(js, tool.clone(), &[])?;
        let description = bind_callback(js, &tool, move |[tool, _, _]| js.get(&tool, "description"))?;
        let description = self
            .surface
            .policy("tools.resultDescription", self.get("facts")?, description)?;
        js.set(&fields, "description", &description)?;
        let state = js.record(&[("tool", tool), ("data", self.surface.data.clone())])?;
        let execute = bind_callback(js, &state, move |[state, args, context]| {
            result(js, state, args, context)
        })?;
        js.set(&fields, "execute", &execute)?;
        Ok(fields)
    }
}

fn result<J: Js>(js: J, state: J::Value, args: J::Value, context: J::Value) -> JsResult<J> {
    let surface = Surface {
        js,
        data: js.get(&state, "data")?,
    };
    promise(js, |scope| async move {
        let inputs = js.record(&[("state", state.clone()), ("args", args.clone())])?;
        let read = bind_callback(js, &inputs, move |[inputs, _, _]| {
            let surface = Surface {
                js,
                data: js.get(&js.get(&inputs, "state")?, "data")?,
            };
            let args = js.get(&inputs, "args")?;
            surface.lookup(&args)
        })?;
        surface.policy("readResult", args.clone(), read)?;
        scope
            .wait_result(js.call(&js.get(&state, "tool")?, "execute", &[args, context]))
            .await
    })
}
