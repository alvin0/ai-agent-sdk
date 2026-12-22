use super::{Js, JsResult, Scope, Tools, as_text, overlay};
use crate::js_glue::agent::loop_tools::aborted;

impl<J: Js> Tools<J> {
    pub(super) fn slot_effect(&self, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "callerAborted" => aborted(js, &js.get(&self.get("options")?, "signal")?),
            "deadlineAborted" => aborted(js, &self.get("deadline")?),
            "restrict" => js.opt_call(&self.get("internal")?, "restrict", &[self.get("call")?]),
            "declineReason" => js.opt_call(&self.get("internal")?, "decline", &[self.get("call")?]),
            "recover" => self.recover(),
            "preflight" => self.preflight(),
            "budgetStop" => {
                let reason = js.get(&self.get("options")?, "declineReason")?;
                Ok(if js.nullish(&reason) {
                    js.string("tool-calls")
                } else {
                    reason
                })
            }
            "result" => self.record_result(payload),
            "dispatchCancelled" => {
                js.set(&self.get("stages")?, "authorized", &js.undefined())?;
                self.record_result(payload)
            }
            "decline" => {
                self.set("declined", &js.boolean(true))?;
                let value = js.record(&[("value", js.undefined())])?;
                js.spread(&value, payload)?;
                self.record_result(value)
            }
            "reserve" => {
                let admission = js.get(&self.get("step")?, "admission")?;
                let ticket = js.call(
                    &admission,
                    "reserve",
                    &[js.boolean(js.equal(&payload, &js.boolean(true)))],
                )?;
                self.set("ticket", &ticket)?;
                Ok(js.boolean(!js.is_undefined(&ticket)))
            }
            "release" => js.opt_call(&self.get("ticket")?, "release", &[]),
            "beginStage" => self.begin_stage(&payload),
            "launch" => self.launch(),
            "hasAuthorization" => Ok(js.boolean(!js.is_undefined(&js.get(&self.get("stages")?, "authorized")?))),
            "render" => self.render(),
            "snapshot" => {
                let result = self.hook(
                    "immutableResult",
                    &[self.result()?, js.get(&self.get("step")?, "maxResultBytes")?],
                )?;
                self.set_result(&result)?;
                Ok(js.undefined())
            }
            "endSpan" => js.call(&self.get("stages")?, "endSpan", &[]),
            "appendContext" => self.append_context(),
            _ => Err(js.error("TypeError", "Unknown scheduled tool effect")),
        }
    }

    pub(super) async fn slot_async(&self, scope: &Scope<J>, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "open" => self.open_slot(scope).await,
            "closeProgram" => self.close_program(scope).await,
            "bound" => {
                let spill = js.boolean(js.equal(&payload, &js.boolean(true)));
                let result = self.hook(
                    "boundOutput",
                    &[self.get("options")?, self.get("call")?, self.result()?, spill],
                )?;
                self.set_result(&scope.wait_result(Ok(result)).await?)?;
                Ok(js.undefined())
            }
            "publish" => self.publish(scope).await,
            _ => Err(js.error("TypeError", "Unknown scheduled tool effect")),
        }
    }

    async fn open_slot(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let options = self.get("options")?;
        let call = self.get("call")?;
        if !self.flag(&js.get(&options, "signal")?, "aborted")? && !self.flag(&self.get("signal")?, "aborted")? {
            self.set(
                "recovered",
                &js.opt_call(&options, "recover", std::slice::from_ref(&call))?,
            )?;
        }
        js.call(
            &js.get(&options, "history")?,
            "append",
            &[js.record(&[
                ("kind", js.string("tool-call")),
                ("callId", js.get(&call, "callId")?),
                ("name", js.get(&call, "toolName")?),
                ("rawArguments", js.get(&call, "rawArguments")?),
            ])?],
        )?;
        let recovered = js.boolean(!js.is_undefined(&self.get("recovered")?));
        scope
            .wait_result(js.call(&self.get("stages")?, "startSpan", &[recovered]))
            .await?;
        let event = js.record(&[
            ("type", js.string("tool-call")),
            ("call", call),
            ("trace", self.get("trace")?),
        ])?;
        scope.wait_result(self.hook("emitEvent", &[options, event])).await
    }

    fn recover(&self) -> JsResult<J> {
        let js = self.js;
        let result = self.get("recovered")?;
        if js.is_undefined(&result) {
            return Ok(js.boolean(false));
        }
        self.set("recoveredSlot", &js.boolean(true))?;
        self.record_result(result)?;
        Ok(js.boolean(true))
    }

    fn preflight(&self) -> JsResult<J> {
        let js = self.js;
        let name = js.get(&self.get("call")?, "toolName")?;
        let catalog = js.get(&self.get("options")?, "catalog")?;
        let definition = js.call(&catalog, "get", std::slice::from_ref(&name))?;
        let programs = js.get(&self.get("step")?, "programs")?;
        js.record(&[
            ("exempt", js.boolean(self.flag(&definition, "budgetExempt")?)),
            ("program", js.call(&programs, "has", &[name])?),
            (
                "exclusive",
                js.boolean(js.equal(&js.get(&self.get("prepared")?, "mode")?, &js.string("exclusive"))),
            ),
        ])
    }

    fn begin_stage(&self, stage: &J::Value) -> JsResult<J> {
        let js = self.js;
        let stages = self.get("stages")?;
        match as_text(js, stage)?.as_str() {
            "authorization" => {
                let prepared = self.get("prepared")?;
                let signal = self.get("signal")?;
                let options = overlay(
                    js,
                    js.get(&prepared, "options")?,
                    &[
                        ("signal", signal.clone()),
                        ("teardownTimeoutMs", js.get(&self.get("step")?, "teardownTimeoutMs")?),
                    ],
                )?;
                let context = overlay(js, js.get(&prepared, "context")?, &[("signal", signal)])?;
                let entry = overlay(js, prepared, &[("options", options), ("context", context)])?;
                js.call(&stages, "authorize", &[entry])
            }
            "checkpoint" => js.call(&stages, "checkpoint", &[]),
            "execution" => {
                let pending = self.get("pending")?;
                let pending = if js.nullish(&pending) {
                    js.call(&js.global_value("Promise")?, "resolve", &[self.result()?])?
                } else {
                    pending
                };
                js.call(&stages, "execute", &[pending])
            }
            "finalization" => js.call(&stages, "finalize", &[]),
            _ => Err(js.error("TypeError", "Unknown tool stage")),
        }
    }

    fn launch(&self) -> JsResult<J> {
        let js = self.js;
        if !self.attach_program()? {
            return Ok(js.undefined());
        }
        js.call(&self.get("ticket")?, "confirm", &[])?;
        let authorized = js.get(&self.get("stages")?, "authorized")?;
        let activity = js.get(&self.get("internal")?, "onToolActivity")?;
        let waits = self.get("waits")?;
        let awaits_person = js.boolean(self.flag(&js.get(&authorized, "tool")?, "awaitsPerson")?);
        let settled = js.call(
            &js.get(&self.hooks, "ProgramWaits")?,
            "trackActivity",
            &[activity, awaits_person, waits.clone()],
        )?;
        let pending = self.hook("dispatchAuthorizedToolCall", &[authorized, waits])?;
        self.set("pending", &pending)?;
        self.set("dispatched", &js.boolean(true))?;
        js.call(&pending, "then", &[settled.clone(), settled])?;
        Ok(js.undefined())
    }

    fn attach_program(&self) -> JsResult<J, bool> {
        let js = self.js;
        let call = self.get("call")?;
        let step = self.get("step")?;
        let programs = js.get(&step, "programs")?;
        let grant = js.call(&programs, "get", &[js.get(&call, "toolName")?])?;
        if js.is_undefined(&grant) {
            return Ok(true);
        }
        let tools = self.hook(
            "resolveGrant",
            &[
                grant.clone(),
                js.get(&step, "programCatalog")?,
                js.new_instance("Set", &[js.call(&programs, "keys", &[])?])?,
            ],
        )?;
        let failure = self.hook("grantSizeError", std::slice::from_ref(&tools))?;
        if js.truthy(&failure) {
            js.set(&self.get("stages")?, "authorized", &js.undefined())?;
            self.record_result(self.hook(
                "toolFailure",
                &[js.get(&failure, "message")?, js.get(&failure, "code")?],
            )?)?;
            return Ok(false);
        }
        let grant = js.record(&[("maxCalls", js.get(&grant, "maxCalls")?), ("tools", tools)])?;
        let outer = js.record(&[
            ("call", call),
            ("trace", self.get("trace")?),
            ("signal", self.get("signal")?),
            ("waits", self.get("waits")?),
        ])?;
        let program = self.construct("ProgramRun", &[self.get("options")?, step, grant, outer])?;
        self.set("program", &program)?;
        let bind = js.function(move |[program, signal, _]| js.call(&program, "bindExecutionSignal", &[signal]))?;
        let bind = js.bind_private(&bind, &[js.undefined(), program.clone()])?;
        self.hook(
            "attachNestedToolPort",
            &[
                js.get(&self.get("stages")?, "authorized")?,
                js.get(&program, "port")?,
                bind,
            ],
        )?;
        Ok(true)
    }

    async fn close_program(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let program = self.get("program")?;
        if !js.truthy(&program) {
            return Ok(js.undefined());
        }
        let timeout = js.get(&self.get("step")?, "teardownTimeoutMs")?;
        let closed = scope
            .wait_result(js.call(&program, "close", std::slice::from_ref(&timeout)))
            .await?;
        if !js.truthy(&closed) {
            let error = self.hook(
                "teardownFailure",
                &[
                    js.get(&self.get("call")?, "toolName")?,
                    js.string("nested call"),
                    timeout,
                    js.undefined(),
                ],
            )?;
            return Err(js.throw(error));
        }
        let fatal = js.get(&program, "fatal")?;
        if !js.is_undefined(&fatal) {
            return Err(js.throw(fatal));
        }
        Ok(js.undefined())
    }

    fn render(&self) -> JsResult<J> {
        let js = self.js;
        let result = self.result()?;
        let result = if !js.truthy(&js.get(&result, "isError")?)
            && !js.is_undefined(&js.opt_get(&self.get("program")?, "concludedBy")?)
        {
            overlay(js, result, &[("concludesTurn", js.boolean(true))])?
        } else {
            result
        };
        self.set_result(&self.hook(
            "renderToolError",
            &[result, js.get(&self.get("options")?, "toolErrorRendering")?],
        )?)?;
        Ok(js.undefined())
    }

    async fn publish(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let result = self.result()?;
        let call = self.get("call")?;
        let options = self.get("options")?;
        let id = js.get(&call, "callId")?;
        let message = self.hook(
            "createToolResultMessage",
            &[js.record(&[
                ("callId", id.clone()),
                ("content", self.array_from(js.get(&result, "content")?)?),
                ("isError", js.get(&result, "isError")?),
            ])?],
        )?;
        js.call(
            &js.get(&options, "history")?,
            "append",
            &[js.record(&[
                ("kind", js.string("tool-result")),
                ("callId", id),
                ("message", message),
                ("result", result.clone()),
            ])?],
        )?;
        let flags = js.record(&[
            ("declined", js.boolean(js.truthy(&self.get("declined")?))),
            ("recovered", js.boolean(js.truthy(&self.get("recoveredSlot")?))),
            ("dispatched", js.boolean(js.truthy(&self.get("dispatched")?))),
        ])?;
        let event = self.hook("agentPolicy", &[js.string("loopToolResultEvent"), flags])?;
        let event = overlay(
            js,
            event,
            &[("call", call), ("result", result), ("trace", self.get("trace")?)],
        )?;
        scope.wait_result(self.hook("emitEvent", &[options, event])).await
    }

    fn append_context(&self) -> JsResult<J> {
        let js = self.js;
        let result = self.result()?;
        if js.is_undefined(&js.get(&result, "additionalContext")?) {
            return Ok(js.undefined());
        }
        let producer = js.call(
            &js.string("tool:"),
            "concat",
            &[js.get(&self.get("call")?, "toolName")?],
        )?;
        let source = js.record(&[("kind", js.string("app")), ("producer", producer)])?;
        let content = self.array_from(js.get(&result, "additionalContext")?)?;
        let message = self.hook(
            "createUserMessage",
            &[js.record(&[("content", content), ("source", source)])?],
        )?;
        js.call(
            &js.get(&self.get("options")?, "history")?,
            "append",
            &[js.record(&[("kind", js.string("user")), ("message", message)])?],
        )?;
        Ok(js.undefined())
    }

    fn array_from(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Array")?, "from", &[value])
    }
}
