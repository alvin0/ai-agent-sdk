mod effects;

use super::{Js, JsResult, Tools, as_text};
use crate::js_glue::{
    agent::overlay,
    promise::{Scope, promise},
};

pub(in crate::js_glue::agent) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    match as_text(js, &js.get(args, "0")?)?.as_str() {
        "open" => open(js, args, hooks),
        "drive" => {
            let slot = Tools {
                js,
                state: js.get(args, "1")?,
                hooks,
            };
            let phase = js.get(args, "2")?;
            promise(js, move |scope| async move { slot.drive(&scope, &phase).await })
        }
        "close" => {
            let dispose = js.get(&js.get(args, "1")?, "dispose")?;
            if !js.is_undefined(&dispose) {
                js.invoke(&dispose, &js.undefined(), &[])?;
            }
            Ok(js.undefined())
        }
        _ => Err(js.error("TypeError", "Unknown scheduled tool operation")),
    }
}

fn open<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let slot = Tools {
        js,
        state: js.object()?,
        hooks,
    };
    for (index, key) in [("1", "options"), ("2", "prepared"), ("3", "step"), ("4", "internal")] {
        slot.set(key, &js.get(args, index)?)?;
    }
    let call = js.get(&js.get(&slot.get("prepared")?, "options")?, "call")?;
    slot.set("call", &call)?;
    let options = slot.get("options")?;
    let name = js.get(&call, "toolName")?;
    let definition = js.call(&js.get(&options, "catalog")?, "get", std::slice::from_ref(&name))?;
    let step = slot.get("step")?;
    let duration = if slot.flag(&definition, "awaitsPerson")? {
        js.get(&definition, "timeoutMs")?
    } else {
        js.get(&step, "maxDurationMs")?
    };
    slot.set("duration", &duration)?;
    let waits = if js.truthy(&js.get(args, "5")?) && js.truthy(&js.call(&js.get(&step, "programs")?, "has", &[name])?) {
        slot.construct("ProgramWaits", &[])?
    } else {
        js.undefined()
    };
    slot.set("waits", &waits)?;
    let deadline = slot.deadline(&duration, &waits)?;
    slot.set("deadline", &deadline)?;
    let signal = js.combine_abort_signals(&[js.get(&options, "signal")?, deadline])?;
    slot.set("signal", &signal)?;
    let parent = js.get(&options, "parentTrace")?;
    let trace = slot.child_trace(&parent)?;
    slot.set("trace", &trace)?;
    let stages = slot.construct(
        "ToolStages",
        &[options, call, trace, signal, js.get(&step, "teardownTimeoutMs")?],
    )?;
    slot.set("stages", &stages)?;
    Ok(slot.state)
}

impl<J: Js> Tools<J> {
    fn deadline(&self, duration: &J::Value, waits: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.is_undefined(duration) && js.is_undefined(waits) {
            return js.call(
                &js.global_value("AbortSignal")?,
                "timeout",
                std::slice::from_ref(duration),
            );
        }
        let controller = js.new_instance("AbortController", &[])?;
        let signal = js.get(&controller, "signal")?;
        if !js.is_undefined(duration) {
            let expire = js.function(move |[controller, _, _]| {
                let reason = js.new_instance(
                    "DOMException",
                    &[
                        js.string("The operation was aborted due to timeout"),
                        js.string("TimeoutError"),
                    ],
                )?;
                js.call(&controller, "abort", &[reason])
            })?;
            let expire = js.call(&expire, "bind", &[js.undefined(), controller])?;
            self.set("dispose", &js.call(waits, "timer", &[duration.clone(), expire])?)?;
        }
        Ok(signal)
    }

    pub(super) fn child_trace(&self, parent: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            ("traceId", js.get(parent, "traceId")?),
            ("spanId", self.hook("createSpanId", &[])?),
            ("parentSpanId", js.get(parent, "spanId")?),
        ])
    }

    async fn drive(&self, scope: &Scope<J>, phase: &J::Value) -> JsResult<J> {
        let js = self.js;
        let steps = self.get("step")?;
        let exclusive = js.equal(phase, &js.string("exclusive"));
        let input = js.record(&[
            ("duration", self.get("duration")?),
            ("stepDuration", js.get(&steps, "maxDurationMs")?),
            ("teardown", js.get(&steps, "teardownTimeoutMs")?),
            ("commit", js.boolean(js.equal(phase, &js.string("commit")))),
            ("exclusive", js.boolean(exclusive)),
        ])?;
        let callbacks = self.slot_callbacks(exclusive)?;
        let errors = js.call(&self.get("stages")?, "errors", &[])?;
        js.call(
            &errors,
            "set",
            &[js.string("renderFailure"), self.error_effect(Self::render_failure)?],
        )?;
        js.call(
            &errors,
            "set",
            &[js.string("publishFailure"), self.error_effect(Self::publish_failure)?],
        )?;
        let summary = self.task(scope, ("loopSlot", input), (callbacks, errors)).await?;
        js.record(&[
            ("summary", summary),
            ("result", self.result()?),
            ("concludedBy", self.conclusion(exclusive)?),
        ])
    }

    fn slot_callbacks(&self, exclusive: bool) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.object()?;
        for name in [
            "callerAborted",
            "deadlineAborted",
            "restrict",
            "recover",
            "preflight",
            "declineReason",
            "budgetStop",
            "result",
            "dispatchCancelled",
            "decline",
            "reserve",
            "release",
            "beginStage",
            "launch",
            "hasAuthorization",
            "render",
            "snapshot",
            "endSpan",
            "appendContext",
        ] {
            js.set(&callbacks, name, &self.effect(name, Self::slot_effect)?)?;
        }
        for name in ["open", "closeProgram", "bound", "publish"] {
            js.set(&callbacks, name, &self.effect(name, Self::slot_async_effect)?)?;
        }
        let summary = self.effect("summary", move |slot, _, _| slot.summary(exclusive))?;
        js.set(&callbacks, "summary", &summary)?;
        let stages = self.get("stages")?;
        for key in ["aborted", "awaitStage", "settleStage"] {
            js.set(&callbacks, key, &js.get(&stages, key)?)?;
        }
        Ok(callbacks)
    }

    fn slot_async_effect(&self, name: &'static str, payload: J::Value) -> JsResult<J> {
        let slot = self.clone();
        promise(self.js, move |scope| async move {
            slot.slot_async(&scope, name, payload).await
        })
    }

    pub(super) fn result(&self) -> JsResult<J> {
        self.js.get(&self.get("stages")?, "result")
    }

    pub(super) fn set_result(&self, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.get("stages")?, "result", value)
    }

    fn record_result(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set_result(&value)?;
        self.set("pending", &js.call(&js.global_value("Promise")?, "resolve", &[value])?)?;
        Ok(js.undefined())
    }

    fn conclusion(&self, exclusive: bool) -> JsResult<J> {
        let js = self.js;
        if exclusive {
            let program = js.opt_get(&self.get("program")?, "concludedBy")?;
            if !js.nullish(&program) {
                return Ok(program);
            }
        }
        let result = self.result()?;
        let concludes = js.opt_get(&result, "concludesTurn")?;
        let consider = if exclusive {
            js.truthy(&concludes)
        } else {
            !js.truthy(&js.opt_get(&result, "isError")?) && js.equal(&concludes, &js.boolean(true))
        };
        if consider {
            js.get(&self.get("call")?, "toolName")
        } else {
            Ok(js.undefined())
        }
    }

    fn summary(&self, exclusive: bool) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            ("dispatched", js.boolean(js.truthy(&self.get("dispatched")?))),
            ("declined", js.boolean(js.truthy(&self.get("declined")?))),
            ("concludes", js.boolean(!js.is_undefined(&self.conclusion(exclusive)?))),
        ])
    }

    fn render_failure(&self, payload: J::Value, resolver: J::Value) -> JsResult<J> {
        let js = self.js;
        let error = self.resolve(&resolver, payload)?;
        js.opt_call(&self.get("program")?, "abort", std::slice::from_ref(&error))?;
        let options = self.get("options")?;
        let safe = self.hook(
            "publicToolException",
            &[error.clone(), js.get(&options, "publicErrorsOnly")?],
        )?;
        let failure = self.hook(
            "toolFailure",
            &[
                self.hook("messageOf", std::slice::from_ref(&safe))?,
                self.hook("errorCode", &[safe])?,
            ],
        )?;
        let rendered = self.hook("renderToolError", &[failure, js.get(&options, "toolErrorRendering")?])?;
        self.set_result(&rendered)?;
        Ok(js.boolean(js.equal(&self.hook("toolErrorDisposition", &[error])?, &js.string("fatal"))))
    }

    fn publish_failure(&self, payload: J::Value, resolver: J::Value) -> JsResult<J> {
        let js = self.js;
        let error = self.resolve(&resolver, payload)?;
        let event = js.record(&[
            ("type", js.string("span-end")),
            ("trace", self.get("trace")?),
            ("at", self.hook("now", &[])?),
            ("status", js.string("error")),
            (
                "error",
                js.record(&[
                    ("type", js.string("ToolPublicationError")),
                    ("message", self.hook("messageOf", std::slice::from_ref(&error))?),
                    ("code", self.hook("errorCode", &[error])?),
                ])?,
            ),
        ])?;
        self.hook("emitEvent", &[self.get("options")?, event])
    }
}
