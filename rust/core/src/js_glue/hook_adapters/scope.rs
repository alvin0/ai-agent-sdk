mod fire;
mod invoke;
mod values;

use super::{Hooks, Js, JsResult, overlay};
use crate::js_glue::{callback::callback_with, promise::promise};

#[derive(Clone)]
struct Driver<J: Js> {
    hooks: Hooks<J>,
    state: J::Value,
}

pub(in crate::js_glue) fn factory<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    callback_with(js, &api, dispatch)
}

fn dispatch<J: Js>(js: J, api: J::Value, args: &[J::Value]) -> JsResult<J> {
    let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
    let name = js.text(&arg(0)).unwrap_or_default();
    let hooks = Hooks {
        js,
        api,
        scope: js.undefined(),
    };
    match name.as_str() {
        "inbox" => inbox(js),
        "discard" => discard(js, &arg(1)),
        "capture" => sources(js, arg(1)),
        "match" => values::matches(&hooks, arg(1), arg(2), arg(3)),
        "context" => context(&hooks, arg(1)),
        "error" => values::error_info(&hooks, arg(1)),
        "scope" => Driver::create(hooks, [arg(1), arg(2), arg(3), arg(4)]),
        _ => Err(js.error("TypeError", "Unknown hook driver operation")),
    }
}

fn sources<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_array(&value)? {
        js.call(&js.global_value("Array")?, "from", &[value])
    } else {
        js.array(&[value])
    }
}

fn inbox<J: Js>(js: J) -> JsResult<J> {
    js.record(&[
        ("pending", js.array(&[])?),
        ("context", js.array(&[])?),
        ("controller", js.new_instance("AbortController", &[])?),
    ])
}

fn discard<J: Js>(js: J, inbox: &J::Value) -> JsResult<J> {
    js.call(&js.get(inbox, "controller")?, "abort", &[])?;
    for key in ["pending", "context"] {
        js.set(&js.get(inbox, key)?, "length", &js.number(0.0))?;
    }
    Ok(js.undefined())
}

fn context<J: Js>(hooks: &Hooks<J>, text: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let source = js.record(&[("kind", js.string("app")), ("producer", js.string("lifecycle-hooks"))])?;
    let block = js.record(&[("type", js.string("text")), ("text", text)])?;
    hooks.api(
        "createUserMessage",
        &[js.record(&[("source", source), ("content", js.array(&[block])?)])?],
    )
}

impl<J: Js> Driver<J> {
    fn create(hooks: Hooks<J>, [registrations, identity, signal, options]: [J::Value; 4]) -> JsResult<J> {
        let js = hooks.js;
        let candidate = js.get(&options, "inbox")?;
        let inbox = if js.nullish(&candidate) { inbox(js)? } else { candidate };
        let state = js.record(&[
            ("registrations", registrations),
            ("identity", identity),
            ("signal", signal),
            ("options", options),
            ("inbox", inbox),
            ("position", js.object()?),
            ("workerStarted", js.boolean(false)),
        ])?;
        let facade = js.object()?;
        let bound = js.record(&[("state", state), ("api", hooks.api)])?;
        for name in [
            "setPosition",
            "stopReason",
            "workerStarted",
            "fire",
            "discard",
            "notify",
            "flush",
        ] {
            let method = callback_with(js, &bound, move |js, bound, args| {
                let hooks = Hooks {
                    js,
                    api: js.get(&bound, "api")?,
                    scope: js.undefined(),
                };
                Self {
                    hooks,
                    state: js.get(&bound, "state")?,
                }
                .method(name, args)
            })?;
            if matches!(name, "stopReason" | "workerStarted") {
                let desc = js.record(&[
                    ("get", method),
                    ("enumerable", js.boolean(true)),
                    ("configurable", js.boolean(true)),
                ])?;
                js.call(
                    &js.global_value("Object")?,
                    "defineProperty",
                    &[facade.clone(), js.string(name), desc],
                )?;
            } else {
                js.set(&facade, name, &method)?;
            }
        }
        Ok(facade)
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.hooks.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "setPosition" => {
                js.set(&self.state, "position", &arg(0))?;
                Ok(js.undefined())
            }
            "stopReason" | "workerStarted" => self.get(name),
            "discard" => discard(js, &self.get("inbox")?),
            "fire" => self.fire([arg(0), arg(1), arg(2), arg(3)]),
            "notify" => self.publish(arg(0), &js.record(&[("systemMessage", arg(1))])?, self.get("position")?),
            "flush" => self.flush(),
            _ => Err(js.error("TypeError", "Unknown hook scope method")),
        }
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.hooks.js.get(&self.state, key)
    }

    fn inbox(&self, key: &str) -> JsResult<J> {
        self.hooks.js.get(&self.get("inbox")?, key)
    }

    fn start(&self, name: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let data = js.record(&[("name", name)])?;
        js.opt_call(
            &js.get(&self.get("options")?, "accounting")?,
            "startOperation",
            &[js.string("hook"), js.record(&[("data", data)])?],
        )
    }

    fn end(&self, operation: J::Value, status: J::Value, error: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        if !js.is_undefined(&operation) {
            js.opt_call(
                &js.get(&self.get("options")?, "accounting")?,
                "endOperation",
                &[operation, status, js.record(&[("error", error)])?],
            )?;
        }
        Ok(js.undefined())
    }

    fn log(&self, name: J::Value, error: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let logger = js.get(&self.get("options")?, "logger")?;
        if !js.nullish(&logger) {
            let output = js.record(&[("name", name)])?;
            js.spread(&output, values::error_info(&self.hooks, error)?)?;
            js.call(&logger, "warn", &[js.string("Lifecycle hook failed"), output])?;
        }
        Ok(js.undefined())
    }

    fn publish(&self, event: J::Value, output: &J::Value, at: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let driver = self.clone();
        let output = output.clone();
        promise(js, |job| async move {
            let extra = js.get(&output, "additionalContext")?;
            if js.truthy(&extra) {
                js.call(
                    &driver.inbox("context")?,
                    "push",
                    &[js.get(&output, "additionalContext")?],
                )?;
            }
            if js.truthy(&js.get(&output, "systemMessage")?) {
                let message = overlay(js, driver.get("identity")?, &[])?;
                js.spread(&message, at)?;
                js.set(&message, "type", &js.string("hook-system-message"))?;
                js.set(&message, "hookEventName", &event)?;
                js.set(&message, "message", &js.get(&output, "systemMessage")?)?;
                job.wait_result(js.call(&driver.get("options")?, "emit", &[message]))
                    .await?;
            }
            Ok(js.undefined())
        })
    }

    fn flush(&self) -> JsResult<J> {
        let driver = self.clone();
        let js = self.hooks.js;
        promise(js, |job| async move {
            let state = js.object()?;
            let effects = driver.hooks.effects(
                (driver.clone(), state),
                &["takeSettled", "record", "publish", "takeContext"],
                |_, (driver, state), name, raw| driver.flush_effect(&state, name, raw),
            )?;
            let output = job
                .wait_result(driver.hooks.task("hookFlush", js.object()?, effects))
                .await?;
            if js.nullish(&output) {
                js.array(&[])
            } else {
                js.array(&[context(&driver.hooks, output)?])
            }
        })
    }

    fn flush_effect(&self, state: &J::Value, name: &str, raw: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let entry = js.get(state, "entry")?;
        match name {
            "takeSettled" => self.take_settled(state, raw),
            "record" => {
                let failure = js.opt_get(&js.get(&entry, "result")?, "failure")?;
                let status = js.opt_get(&failure, "status")?;
                let status = if js.nullish(&status) {
                    js.string("success")
                } else {
                    status
                };
                self.end(
                    self.start(js.get(&entry, "name")?)?,
                    status,
                    js.opt_get(&failure, "error")?,
                )
            }
            "publish" => self.publish(
                js.get(&entry, "event")?,
                &js.get(&js.get(&entry, "result")?, "output")?,
                js.get(&entry, "position")?,
            ),
            _ => js.call(&self.inbox("context")?, "splice", &[js.number(0.0)]),
        }
    }

    fn take_settled(&self, state: &J::Value, index: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let pending = self.inbox("pending")?;
        let candidate = super::at(js, &pending, &index)?;
        if js.is_undefined(&candidate) {
            return Ok(js.null());
        }
        let result = js.get(&candidate, "result")?;
        if js.is_undefined(&result) {
            return Ok(js.string("waiting"));
        }
        js.call(&pending, "splice", &[index, js.number(1.0)])?;
        js.set(state, "entry", &candidate)?;
        Ok(js.string(if js.nullish(&result) { "dropped" } else { "ready" }))
    }
}
