use super::{Js, JsResult, Scope, Tools, as_text};

impl<J: Js> Tools<J> {
    pub(super) async fn drive_child(&self, scope: &Scope<J>, retain: bool) -> JsResult<J> {
        let js = self.js;
        let call = self.get("call")?;
        let input = js.record(&[
            ("tool", js.get(&call, "toolName")?),
            ("teardown", js.get(&self.get("step")?, "teardownTimeoutMs")?),
            ("retain", js.boolean(retain)),
        ])?;
        let callbacks = self.child_callbacks()?;
        let errors = js.call(&self.get("stages")?, "errors", &[])?;
        js.call(
            &errors,
            "set",
            &[
                js.string("executionFailure"),
                self.error_effect(Self::execution_failure)?,
            ],
        )?;
        let output = self
            .task(scope, ("loopProgramChild", input), (callbacks, errors))
            .await?;
        self.freeze(if js.nullish(&output) {
            self.get("success")?
        } else {
            output
        })
    }

    fn child_callbacks(&self) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.object()?;
        for name in [
            "spanStart",
            "spanEnd",
            "prepare",
            "reserve",
            "confirm",
            "release",
            "beginStage",
            "current",
            "fatal",
            "result",
            "snapshot",
            "latchBudget",
            "latchStale",
            "staleResult",
            "refusal",
            "isError",
            "concludes",
            "conclude",
            "resultRefusal",
            "hasValue",
            "schema",
            "success",
        ] {
            js.set(&callbacks, name, &self.effect(name, Self::child_effect)?)?;
        }
        let stages = self.get("stages")?;
        for key in ["awaitStage", "settleStage", "aborted"] {
            js.set(&callbacks, key, &js.get(&stages, key)?)?;
        }
        Ok(callbacks)
    }

    fn program(&self) -> JsResult<J, Self> {
        Ok(Self {
            js: self.js,
            state: self.get("program")?,
            hooks: self.hooks.clone(),
        })
    }

    fn parent_call_id(&self) -> JsResult<J> {
        self.js.get(&self.js.get(&self.get("outer")?, "call")?, "callId")
    }

    fn tool_name(&self) -> JsResult<J> {
        self.js.get(&self.get("call")?, "toolName")
    }

    fn child_effect(&self, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "spanStart" => js.call(
                &self.get("stages")?,
                "startSpan",
                &[js.undefined(), self.parent_call_id()?],
            ),
            "spanEnd" => js.call(&self.get("stages")?, "endSpan", &[payload]),
            "prepare" => self.prepare_child(),
            "reserve" => self.reserve_child(),
            "confirm" => js.call(&self.get("ticket")?, "confirm", &[]),
            "release" => js.opt_call(&self.get("ticket")?, "release", &[]),
            "beginStage" => self.child_stage(&payload),
            "current" => self.program()?.current(&self.tool_name()?),
            "fatal" => Ok(js.boolean(!js.is_undefined(&self.program()?.get("fatal")?))),
            "result" => {
                self.set_result(&payload)?;
                Ok(js.undefined())
            }
            "snapshot" => {
                let maximum = js.get(&self.get("step")?, "maxResultBytes")?;
                self.set_result(&self.hook("immutableResult", &[self.result()?, maximum])?)?;
                Ok(js.undefined())
            }
            "latchBudget" => self.program()?.transition("budget", js.null()),
            "latchStale" => self.program()?.transition("changed", self.tool_name()?),
            "staleResult" => self.stale_result(),
            "refusal" => self.program()?.transition("refusal", js.null()),
            "isError" => js.get(&self.result()?, "isError"),
            "concludes" => Ok(js.boolean(self.flag(&self.result()?, "concludesTurn")?)),
            "conclude" => self.program()?.transition("conclude", self.tool_name()?),
            "resultRefusal" => self.result_refusal(),
            "hasValue" => {
                let result = self.result()?;
                let available =
                    !js.truthy(&js.get(&result, "isError")?) && !js.is_undefined(&js.get(&result, "value")?);
                Ok(js.boolean(available))
            }
            "schema" => {
                let schema = js.get(&self.get("definition")?, "experimentalOutputSchema")?;
                if js.is_undefined(&schema) {
                    return Ok(js.string("unsupported"));
                }
                self.hook("checkOutputSchema", &[schema, js.get(&self.result()?, "value")?])
            }
            "success" => {
                self.set("success", &self.publish_child(payload)?)?;
                Ok(js.undefined())
            }
            _ => Err(js.error("TypeError", "Unknown program child effect")),
        }
    }

    fn result_refusal(&self) -> JsResult<J> {
        let js = self.js;
        let result = self.result()?;
        if !js.truthy(&js.get(&result, "isError")?) {
            return Ok(js.null());
        }
        let error = js.get(&result, "error")?;
        self.hook("refuse", &[js.get(&error, "code")?, js.get(&error, "message")?])
    }

    fn stale_result(&self) -> JsResult<J> {
        let js = self.js;
        let name = self.tool_name()?;
        self.program()?.transition("changed", name.clone())?;
        let message = js.call(
            &js.string("\""),
            "concat",
            &[name, js.string("\" changed while the program was running")],
        )?;
        let failure = self.hook("toolFailure", &[message, js.string("PROGRAM_STALE_CATALOG")])?;
        self.set_result(&failure)?;
        Ok(js.undefined())
    }

    fn reserve_child(&self) -> JsResult<J> {
        let js = self.js;
        let admission = js.get(&self.get("step")?, "admission")?;
        let exempt = js.boolean(self.flag(&self.get("definition")?, "budgetExempt")?);
        let ticket = js.call(&admission, "reserve", &[exempt])?;
        self.set("ticket", &ticket)?;
        Ok(js.boolean(!js.is_undefined(&ticket)))
    }

    fn child_stage(&self, stage: &J::Value) -> JsResult<J> {
        let js = self.js;
        let stages = self.get("stages")?;
        match as_text(js, stage)?.as_str() {
            "authorization" => js.call(&stages, "authorize", &[self.get("prepared")?, self.get("waits")?]),
            "checkpoint" => js.call(&stages, "checkpoint", &[self.parent_call_id()?]),
            "execution" => {
                let pending = self.hook("dispatchAuthorizedToolCall", &[js.get(&stages, "authorized")?])?;
                js.call(&stages, "execute", &[pending])
            }
            "finalization" => js.call(&stages, "finalize", &[]),
            _ => Err(js.error("TypeError", "Unknown program child stage")),
        }
    }

    fn prepare_child(&self) -> JsResult<J> {
        let js = self.js;
        let options = self.get("options")?;
        let step = self.get("step")?;
        let call = self.get("call")?;
        self.hook("attachChildWaits", &[call.clone(), self.get("waits")?])?;
        let request = js.record(&[
            ("publicErrorsOnly", js.get(&options, "publicErrorsOnly")?),
            ("catalog", js.get(&step, "programCatalog")?),
            ("call", call),
            ("position", js.get(&options, "position")?),
            ("signal", self.get("signal")?),
            ("teardownTimeoutMs", js.get(&step, "teardownTimeoutMs")?),
            ("parentCallId", self.parent_call_id()?),
        ])?;
        self.copy_defined(&request, &options, &["logger", "interceptors", "approvals"])?;
        self.set("prepared", &self.hook("prepareToolCall", &[request])?)?;
        Ok(js.undefined())
    }

    fn execution_failure(&self, payload: J::Value, resolver: J::Value) -> JsResult<J> {
        let js = self.js;
        let error = self.resolve(&resolver, payload)?;
        let tool_error = js.is_instance(&error, &js.get(&self.hooks, "ToolError")?)?;
        let recoverable = tool_error && js.equal(&js.get(&error, "disposition")?, &js.string("respond-to-model"));
        if !recoverable {
            self.program()?.fatal_error(error.clone(), "fatal")?;
        }
        let message = self.hook("messageOf", std::slice::from_ref(&error))?;
        let code = self.hook("errorCode", &[error])?;
        self.set_result(&self.hook("toolFailure", &[message, code])?)?;
        Ok(js.undefined())
    }

    fn publish_child(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.get(&self.result()?, "value")?;
        let schema = js.get(&options, "schema")?;
        let output = js.record(&[
            ("ok", js.boolean(true)),
            ("value", value.clone()),
            ("schema", schema.clone()),
        ])?;
        if !js.truthy(&js.get(&options, "retain")?) {
            return Ok(output);
        }
        let store = js.get(&self.get("step")?, "programResults")?;
        let saved = self.retain_child(&store, value, schema)?;
        if js.nullish(&saved) {
            js.define(&output, "retainRefused", &js.string("closed"))?;
        } else if js.has(&saved, "handle")? {
            js.define(&output, "handle", &js.get(&saved, "handle")?)?;
        } else {
            js.define(&output, "retainRefused", &js.get(&saved, "refused")?)?;
        }
        Ok(output)
    }

    fn retain_child(&self, store: &J::Value, value: J::Value, schema: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.nullish(store) {
            return Ok(js.undefined());
        }
        let call = self.get("call")?;
        let provenance = js.record(&[
            ("toolName", js.get(&call, "toolName")?),
            ("callId", js.global_call("String", &[js.get(&call, "callId")?])?),
            ("parentCallId", js.global_call("String", &[self.parent_call_id()?])?),
        ])?;
        js.call(
            store,
            "save",
            &[js.record(&[
                ("owner", self.owner_name()?),
                ("value", value),
                ("definition", self.get("definition")?),
                ("schema", schema),
                ("provenance", provenance),
            ])?],
        )
    }
}
