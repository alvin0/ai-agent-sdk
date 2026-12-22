mod arguments;
mod authorization;
mod body;
mod deadline;
mod race;
mod stages;
mod support;

use super::{Js, JsResult, overlay};
use crate::js_glue::promise::promise;

pub(super) use authorization::approve_call;
pub(super) use race::race;
pub(super) use support::dispatch as support;
pub(super) use support::race_async;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    let pipeline = Pipeline { js, hooks };
    match method.as_str() {
        "executeBody" => return pipeline.execute_tool(first, second),
        "authorize" | "body" | "finalize" | "dispatch" => {}
        _ => return Err(js.error("TypeError", "Unknown tool pipeline command")),
    }
    promise(js, move |scope| async move {
        match method.as_str() {
            "authorize" => pipeline.authorize(&scope, first).await,
            "body" => pipeline.body(&scope, first, second).await,
            "finalize" => pipeline.finalize(&scope, first, second).await,
            _ => pipeline.run(&scope, first).await,
        }
    })
}

struct Pipeline<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Pipeline<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn fatal(&self, message: J::Value, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let class = js.get(&self.hooks, "ToolError")?;
        Ok(js.throw(js.call(&class, "fatal", &[message, js.string(code)])?))
    }

    pub(super) fn unknown(&self, name: &J::Value) -> JsResult<J> {
        self.failure(
            self.concat("no tool named \"", name.clone(), "\" is available")?,
            "UNKNOWN_TOOL",
        )
    }

    fn failure(&self, message: J::Value, code: &str) -> JsResult<J> {
        self.hook("toolFailure", &[message, self.js.string(code)])
    }

    fn cancelled(&self) -> JsResult<J> {
        self.failure(
            self.js.string("the call was cancelled before it started"),
            "TOOL_ABORTED_BEFORE_DISPATCH",
        )
    }

    fn concat(&self, prefix: &str, value: J::Value, suffix: &str) -> JsResult<J> {
        let js = self.js;
        // Keep the handle through the JS string operation, including lone UTF-16 surrogates.
        let concat = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
        js.invoke(&concat, &js.string(prefix), &[value, js.string(suffix)])
    }

    fn set_if_defined(&self, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&value) {
            js.define(target, key, &value)?;
        }
        Ok(())
    }

    fn copy_if_defined(&self, to: &J::Value, from: &J::Value, key: &str) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get(from, key)?) {
            js.define(to, key, &js.get(from, key)?)?;
        }
        Ok(())
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(signal, "aborted")?))
    }
}
