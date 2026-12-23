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
        js.call_static(&js.global_value("Array")?, "from", &[value])
    } else {
        js.array(&[value])
    }
}

fn inbox<J: Js>(js: J) -> JsResult<J> {
    js.record_static(&[
        ("pending", js.array(&[])?),
        ("context", js.array(&[])?),
        ("controller", js.new_instance("AbortController", &[])?),
    ])
}

fn discard<J: Js>(js: J, inbox: &J::Value) -> JsResult<J> {
    js.call_static(&js.get_static(inbox, "controller")?, "abort", &[])?;
    for key in ["pending", "context"] {
        js.set_static(&js.get(inbox, key)?, "length", &js.number(0.0))?;
    }
    Ok(js.undefined())
}

fn context<J: Js>(hooks: &Hooks<J>, text: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let source = js.record_static(&[("kind", js.string("app")), ("producer", js.string("lifecycle-hooks"))])?;
    let block = js.record_static(&[("type", js.string("text")), ("text", text)])?;
    hooks.api(
        "createUserMessage",
        &[js.record_static(&[("source", source), ("content", js.array(&[block])?)])?],
    )
}

impl<J: Js> Driver<J> {
    fn create(hooks: Hooks<J>, [registrations, identity, signal, options]: [J::Value; 4]) -> JsResult<J> {
        let js = hooks.js;
        let candidate = js.get_static(&options, "inbox")?;
        let inbox = if js.nullish(&candidate) { inbox(js)? } else { candidate };
        let state = js.record_static(&[
            ("registrations", registrations),
            ("identity", identity),
            ("signal", signal),
            ("options", options),
            ("inbox", inbox),
            ("position", js.object()?),
            ("workerStarted", js.boolean(false)),
        ])?;
        let facade = js.object()?;
        let bound = js.record_static(&[("state", state), ("api", hooks.api)])?;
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
                    api: js.get_static(&bound, "api")?,
                    scope: js.undefined(),
                };
                Self {
                    hooks,
                    state: js.get_static(&bound, "state")?,
                }
                .method(name, args)
            })?;
            if matches!(name, "stopReason" | "workerStarted") {
                let desc = js.record_static(&[
                    ("get", method),
                    ("enumerable", js.boolean(true)),
                    ("configurable", js.boolean(true)),
                ])?;
                js.call_static(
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
                js.set_static(&self.state, "position", &arg(0))?;
                Ok(js.undefined())
            }
            "stopReason" | "workerStarted" => self.get(name),
            "discard" => discard(js, &self.get("inbox")?),
            "fire" => self.fire([arg(0), arg(1), arg(2), arg(3)]),
            "notify" => self.publish(
                arg(0),
                &js.record_static(&[("systemMessage", arg(1))])?,
                self.get("position")?,
            ),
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
        let data = js.record_static(&[("name", name)])?;
        js.opt_call(
            &js.get_static(&self.get("options")?, "accounting")?,
            "startOperation",
            &[js.string("hook"), js.record_static(&[("data", data)])?],
        )
    }

    fn end(&self, operation: J::Value, status: J::Value, error: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        if !js.is_undefined(&operation) {
            js.opt_call(
                &js.get_static(&self.get("options")?, "accounting")?,
                "endOperation",
                &[operation, status, js.record_static(&[("error", error)])?],
            )?;
        }
        Ok(js.undefined())
    }

    fn log(&self, name: J::Value, error: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let logger = js.get_static(&self.get("options")?, "logger")?;
        if !js.nullish(&logger) {
            let output = js.record_static(&[("name", name)])?;
            js.spread(&output, values::error_info(&self.hooks, error)?)?;
            js.call_static(&logger, "warn", &[js.string("Lifecycle hook failed"), output])?;
        }
        Ok(js.undefined())
    }

    fn publish(&self, event: J::Value, output: &J::Value, at: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let driver = self.clone();
        let output = output.clone();
        promise(js, |job| async move {
            let extra = js.get_static(&output, "additionalContext")?;
            if js.truthy(&extra) {
                js.call_static(
                    &driver.inbox("context")?,
                    "push",
                    &[js.get_static(&output, "additionalContext")?],
                )?;
            }
            if js.truthy(&js.get_static(&output, "systemMessage")?) {
                let message = overlay(js, driver.get("identity")?, &[])?;
                js.spread(&message, at)?;
                js.set_static(&message, "type", &js.string("hook-system-message"))?;
                js.set_static(&message, "hookEventName", &event)?;
                js.set_static(&message, "message", &js.get_static(&output, "systemMessage")?)?;
                job.wait_result(js.call_static(&driver.get("options")?, "emit", &[message]))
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
        let entry = js.get_static(state, "entry")?;
        match name {
            "takeSettled" => self.take_settled(state, raw),
            "record" => {
                let failure = js.opt_get_static(&js.get_static(&entry, "result")?, "failure")?;
                let status = js.opt_get_static(&failure, "status")?;
                let status = if js.nullish(&status) {
                    js.string("success")
                } else {
                    status
                };
                self.end(
                    self.start(js.get_static(&entry, "name")?)?,
                    status,
                    js.opt_get_static(&failure, "error")?,
                )
            }
            "publish" => self.publish(
                js.get_static(&entry, "event")?,
                &js.get_static(&js.get_static(&entry, "result")?, "output")?,
                js.get_static(&entry, "position")?,
            ),
            _ => js.call_static(&self.inbox("context")?, "splice", &[js.number(0.0)]),
        }
    }

    fn take_settled(&self, state: &J::Value, index: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let pending = self.inbox("pending")?;
        let candidate = super::at(js, &pending, &index)?;
        if js.is_undefined(&candidate) {
            return Ok(js.null());
        }
        let result = js.get_static(&candidate, "result")?;
        if js.is_undefined(&result) {
            return Ok(js.string("waiting"));
        }
        js.call_static(&pending, "splice", &[index, js.number(1.0)])?;
        js.set_static(state, "entry", &candidate)?;
        Ok(js.string(if js.nullish(&result) { "dropped" } else { "ready" }))
    }
}
