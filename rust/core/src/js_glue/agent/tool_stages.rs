mod init;

use super::{Js, JsResult, overlay, tool_pipeline};
use crate::js_glue::{callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    if operation == "init" {
        return init::init(js, args, &hooks);
    }
    let stage = js.get(args, "1")?;
    let first = js.get(args, "2")?;
    let second = js.get(args, "3")?;
    let stages = Stages { js, stage, hooks };
    match operation.as_str() {
        "awaitStage" => stages.get("observed"),
        "settleStage" => stages.settle(),
        "aborted" => js.get(&stages.get("signal")?, "aborted"),
        "track" => stages.track(first, second),
        "authorize" => stages.authorize(first, second),
        "checkpoint" => stages.checkpoint(first),
        "execute" => stages.execute(first),
        "finalize" => {
            let pending = stages.hook("finalizeToolCall", &[stages.get("authorized")?, stages.get("result")?])?;
            stages.execute(pending)
        }
        "startSpan" => stages.start_span(&first, &second),
        "endSpan" => stages.end_span(first),
        "errors" => stages.errors(),
        _ => Err(js.error("TypeError", "Unknown tool stage operation")),
    }
}

struct Stages<J: Js> {
    js: J,
    stage: J::Value,
    hooks: J::Value,
}

impl<J: Js> Stages<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.stage, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.stage, key, value)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn settle(&self) -> JsResult<J> {
        let js = self.js;
        let running = self.get("running")?;
        promise(js, move |scope| async move {
            let ignore = js.function(move |_| Ok(js.undefined()))?;
            scope.wait_result(js.call(&running, "catch", &[ignore])).await?;
            Ok(js.undefined())
        })
    }

    fn track(&self, pending: J::Value, accept: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("running", &pending)?;
        let watched = tool_pipeline::race(js, pending, self.get("signal")?, true)?;
        let observed = js.call(&watched, "then", &[accept])?;
        self.set("observed", &observed)?;
        js.call(&observed, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        Ok(js.undefined())
    }

    fn authorize(&self, prepared: J::Value, waits: J::Value) -> JsResult<J> {
        let js = self.js;
        let prepared = self.hook(
            "withApprovalEvents",
            &[self.get("host")?, prepared, self.get("trace")?, waits],
        )?;
        let pending = self.hook("authorizeToolCall", &[prepared])?;
        let accept = bind_callback(js, &self.stage, move |[stage, value, _]| {
            let final_result = js.equal(&js.get(&value, "kind")?, &js.string("final"));
            let (target, key) = if final_result {
                ("result", "result")
            } else {
                ("authorized", "call")
            };
            js.set(&stage, target, &js.get(&value, key)?)?;
            Ok(js.boolean(!final_result))
        })?;
        self.track(pending, accept)
    }

    fn checkpoint(&self, parent: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = self.get("host")?;
        let call = self.get("call")?;
        let signal = self.get("signal")?;
        let checkpoint = js.get(&host, "checkpoint")?;
        let pending = if js.nullish(&checkpoint) {
            js.undefined()
        } else {
            let snapshot = js.call(&js.get(&host, "history")?, "snapshot", &[])?;
            let input = js.record(&[
                ("kind", js.string("before-tool-dispatch")),
                ("call", call),
                ("signal", signal),
                ("snapshot", snapshot),
            ])?;
            if !js.is_undefined(&parent) {
                js.define(&input, "parentCallId", &parent)?;
            }
            if !js.is_undefined(&js.get(&host, "logger")?) {
                js.define(&input, "logger", &js.get(&host, "logger")?)?;
            }
            js.invoke(&checkpoint, &host, &[input])?
        };
        self.track(
            js.call(&js.global_value("Promise")?, "resolve", &[pending])?,
            js.undefined(),
        )
    }

    fn execute(&self, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        let accept = bind_callback(js, &self.stage, move |[stage, result, _]| {
            js.set(&stage, "result", &result)?;
            Ok(js.undefined())
        })?;
        self.track(pending, accept)
    }

    fn start_span(&self, recovered: &J::Value, parent: &J::Value) -> JsResult<J> {
        let js = self.js;
        let call = self.get("call")?;
        let input = js.record(&[
            ("callId", js.get(&call, "callId")?),
            ("toolName", js.get(&call, "toolName")?),
            ("rawArguments", js.get(&call, "rawArguments")?),
            ("recovered", recovered.clone()),
            ("parentCallId", parent.clone()),
        ])?;
        let span = self.hook("agentPolicy", &[js.string("loopToolStartEvent"), input])?;
        self.emit(span)
    }

    fn end_span(&self, status: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = self.get("result")?;
        let input = js.record(&[("status", status.clone())])?;
        if js.truthy(&js.get(&result, "isError")?) {
            js.define(&input, "error", &js.get(&result, "error")?)?;
        }
        let span = self.hook("agentPolicy", &[js.string("loopToolEndEvent"), input])?;
        if js.is_undefined(&status) {
            let output = if js.truthy(&js.get(&result, "isError")?) {
                js.record(&[("error", js.get(&result, "error")?)])?
            } else {
                js.get(&result, "value")?
            };
            js.set(&span, "output", &output)?;
        }
        self.emit(span)
    }

    fn emit(&self, span: J::Value) -> JsResult<J> {
        let event = overlay(
            self.js,
            span,
            &[("trace", self.get("trace")?), ("at", self.hook("now", &[])?)],
        )?;
        self.hook("emitEvent", &[self.get("host")?, event])
    }

    fn errors(&self) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[("stage", self.stage.clone()), ("hooks", self.hooks.clone())])?;
        let map = js.new_instance("Map", &[])?;
        for name in ["teardown", "checkpointFailure"] {
            let callback = js.function5(move |[state, raw, _, resolve, _]| {
                let stages = Self {
                    js,
                    stage: js.get(&state, "stage")?,
                    hooks: js.get(&state, "hooks")?,
                };
                stages.error_effect(name, raw, &resolve)
            })?;
            let callback = js.bind_private(&callback, &[js.undefined(), state.clone()])?;
            js.call(&map, "set", &[js.string(name), callback])?;
        }
        Ok(map)
    }

    fn error_effect(&self, name: &str, raw: J::Value, resolve: &J::Value) -> JsResult<J> {
        let js = self.js;
        if name == "teardown" {
            let tool = js.get(&self.get("call")?, "toolName")?;
            let stage = js.get(&raw, "stage")?;
            let timeout = self.get("timeout")?;
            let cause = js.invoke(resolve, &js.undefined(), &[js.get(&raw, "error")?])?;
            return Err(js.throw(self.hook("teardownFailure", &[tool, stage, timeout, cause])?));
        }
        self.set("authorized", &js.undefined())?;
        let error = js.invoke(resolve, &js.undefined(), &[raw])?;
        let result = self.hook(
            "checkpointFailure",
            &[error, js.get(&self.get("host")?, "publicErrorsOnly")?],
        )?;
        self.set("result", &result)?;
        Ok(js.undefined())
    }
}
