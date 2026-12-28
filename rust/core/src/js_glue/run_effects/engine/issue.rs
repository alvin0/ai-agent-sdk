//! Issue a capability synchronously. The JS task owns the one await boundary
//! and invokes the selected continuation, including for synchronous failures.
use super::super::{TEARDOWN_MS, capabilities, hooks};
use super::{Args, Js, JsResult, Run};
use crate::js_glue::tool_flow::question;

impl<J: Js> Run<J> {
    fn port(&self, key: &'static str) -> JsResult<J> {
        self.field("port", key)
    }
    fn argument(&self, key: &'static str) -> JsResult<J> {
        self.field("effect", key)
    }
    fn source(&self, key: &'static str) -> JsResult<J> {
        self.js.opt_get_static(&self.port("direct")?, key)
    }
    fn receipt(&self, kind: &str, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let j = self.js;
        let mut value = vec![("kind", j.string(kind)), ("id", self.get("id")?)];
        value.extend_from_slice(fields);
        j.record_static(&value)
    }
    pub(super) fn issue_capability(&self) -> JsResult<J> {
        let j = self.js;
        let kind = j.text(&self.argument("kind")?).unwrap_or_default();
        match kind.as_str() {
            "listen" => {
                self.put("complete", &bind_pair!(self, heard)?)?;
                // The consumer of a direct turn took the events before this work started.
                j.opt_call(&self.port("direct")?, "listen", &[])
            }
            "checkpointModel" | "checkpointTool" => self.checkpoint_issue(kind == "checkpointModel"),
            "beforeStep" | "requestError" | "terminalHook" => self.turn_issue(),
            "afterToolBatch" => {
                self.put("calls", &self.argument("calls")?)?;
                self.put("complete", &bind_pair!(self, after_batch_done)?)?;
                self.invoke_hook([
                    bind_pair!(self, after_batch_call)?,
                    j.undefined(),
                    j.undefined(),
                    j.undefined(),
                ])
            }
            "maintain" => self.maintain_issue(),
            "spillToolOutput" => self.spill_issue(),
            "resolveModelInput" => {
                self.put("complete", &bind_pair!(self, resolved_input)?)?;
                let registry = self.port("registry")?;
                let method = j.get_static(&registry, "resolveModelInfo")?;
                let [provider, model] = j.read_slots(&self.port("request")?, ["provider", "model"])?;
                j.invoke(&method, &registry, &[provider, model, self.port("signal")?])
                    .or_else(|err| j.member_failure(&method, "registry.resolveModelInfo", err))
            }
            "rejectModelInput" => Err(j.throw(j.construct(
                &self.field("host", "ModelError")?,
                &[self.argument("message")?, self.argument("code")?],
            )?)),
            "model" | "dispatchModel" => self.dispatch_issue(kind == "dispatchModel"),
            "userInput" => {
                self.put("immediate", &j.boolean(true))?;
                j.set_static(&self.parent("port")?, "asked", &self.user_issue()?)?;
                self.receipt("userInputOpened", &[])
            }
            "userInputWait" => {
                self.put("complete", &bind_pair!(self, user_done)?)?;
                self.port("asked")
            }
            "renderToolError" => {
                self.put("immediate", &j.boolean(true))?;
                hooks::immediate(
                    j,
                    &j.array(&[j.undefined(), self.get("effect")?, self.port("direct")?])?,
                )
            }
            "pull" | "closeModel" => self.model_issue(kind == "pull"),
            _ => {
                self.put("immediate", &j.boolean(true))?;
                Ok(j.undefined())
            }
        }
    }
    fn heard(&self, _: Args<J>) -> JsResult<J> {
        self.receipt("listened", &[])
    }
    fn model_issue(&self, pull: bool) -> JsResult<J> {
        let j = self.js;
        let model = self.port("model")?;
        // run-effect-capabilities.ts: model.pull / model.closeForFailure
        if pull {
            let method = j.get_static(&model, "pull")?;
            return j
                .invoke(&method, &model, &[self.get("id")?, self.opt("context", "modelWaitMs")?])
                .or_else(|e| j.member_failure(&method, "model.pull", e));
        }
        let method = j.get_static(&model, "closeForFailure")?;
        let message = self.argument("abortMessage")?;
        let ms = self.source("modelTeardownMs")?;
        let timeout = if j.nullish(&ms) { j.number(TEARDOWN_MS) } else { ms };
        j.invoke(&method, &model, &[self.get("id")?, message, timeout])
            .or_else(|e| j.member_failure(&method, "model.closeForFailure", e))
    }
    fn request_input(&self) -> JsResult<J> {
        self.host(
            "modelInput",
            &[
                self.port("request")?,
                self.get("effect")?,
                self.opt("context", "modelTools")?,
                self.source("forcedSystem")?,
                self.source("trailingSchemas")?,
            ],
        )
    }
    fn dispatch_issue(&self, prepared: bool) -> JsResult<J> {
        let j = self.js;
        let saved = if prepared {
            let value = capabilities::model(
                j,
                &j.array(&[j.undefined(), self.port("checkpoint")?, self.argument("request")?])?,
            )?;
            j.set_static(&self.parent("port")?, "checkpoint", &j.undefined())?;
            Some(value)
        } else {
            None
        };
        let model = self.port("model")?;
        let dispatch = j.get_static(&model, "dispatch")?;
        let input = match saved {
            Some(v) => v,
            None => self.request_input()?,
        };
        j.invoke(
            &dispatch,
            &model,
            &[
                self.get("id")?,
                input,
                self.opt("context", "modelWaitMs")?,
                j.opt_get_static(&self.opt("context", "step")?, "plan")?,
            ],
        )
        .or_else(|e| j.member_failure(&dispatch, "model.dispatch", e))
    }
    fn resolved_input(&self, [info, ..]: Args<J>) -> JsResult<J> {
        let id = self.js.get_static(&info, "id")?;
        let modalities = self.js.get_static(&info, "inputModalities")?;
        self.receipt("modelInputResolved", &[("model", id), ("modalities", modalities)])
    }
    fn user_issue(&self) -> JsResult<J> {
        let j = self.js;
        let work = self.port("work")?;
        if j.is_undefined(&work) {
            return self.user_call(std::array::from_fn(|_| j.undefined()));
        }
        let method = j.get_static(&work, "measure")?;
        j.invoke(
            &method,
            &work,
            &[self.argument("slot")?, j.string("person"), bind_pair!(self, user_call)?],
        )
        .or_else(|e| j.member_failure(&method, "work.measure", e))
    }
    fn user_call(&self, _: Args<J>) -> JsResult<J> {
        let request = self.argument("request")?;
        self.host("deepFreeze", &[self.js.get_static(&request, "questions")?])?;
        self.host(
            "runUserInputEffect",
            &[
                self.js.get_static(&self.port("direct")?, "userInput")?,
                request,
                self.argument("timeoutMs")?,
                self.port("signal")?,
            ],
        )
    }
    fn user_done(&self, [answer, ..]: Args<J>) -> JsResult<J> {
        let answer = question::answer(self.js, [answer, self.field("handles", "fault")?])?;
        self.receipt("userInputSettled", &[("answer", answer)])
    }
    fn maintain_issue(&self) -> JsResult<J> {
        let j = self.js;
        let maintain = self.source("maintain")?;
        if !j.truthy(&maintain) {
            return Err(j.error("Error", "Missing compaction capability"));
        }
        self.put("complete", &bind_pair!(self, maintained)?)?;
        self.put("reject", &bind_pair!(self, maintenance_failed)?)?;
        let trigger = self.argument("trigger")?;
        let model = self.port("model")?;
        let input = j.record_static(&[
            ("context", j.get_static(&model, "invocationContextForProvider")?),
            ("observer", self.port("observer")?),
            ("openScope", j.get_static(&model, "beginObservationScope")?),
            ("finishScope", j.get_static(&model, "takeObservationReceipt")?),
        ])?;
        let team = self.opt("context", "modelTools")?;
        let tools = if j.is_undefined(&team) {
            team
        } else {
            self.input_schemas(&self.port("request")?, team, &self.source("trailingSchemas")?)?
        };
        j.invoke(&maintain, &j.undefined(), &[trigger, input, tools])
    }
    fn maintained(&self, _: Args<J>) -> JsResult<J> {
        self.receipt("maintenanceComplete", &[("failed", self.js.boolean(false))])
    }
    fn maintenance_failed(&self, _: Args<J>) -> JsResult<J> {
        self.receipt("maintenanceComplete", &[("failed", self.js.boolean(true))])
    }
    fn spill_issue(&self) -> JsResult<J> {
        let j = self.js;
        let request = self.argument("request")?;
        crate::js_glue::tool_flow::require_destructurable(j, &request, "text", "effect.request")?;
        let [text, tool, id] = j.read_slots(&request, ["text", "toolName", "callId"])?;
        self.put("complete", &bind_pair!(self, spilled)?)?;
        self.put("reject", &bind_pair!(self, spill_failed)?)?;
        let store = j.get_static(&self.port("direct")?, "spillStore")?;
        j.call_labeled(
            &store,
            ("save", "direct.spillStore.save"),
            &[text, j.record_static(&[("toolName", tool), ("callId", id)])?],
        )
    }
    fn spilled(&self, [saved, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        capabilities::spill(j, &j.array(&[j.undefined(), self.get("id")?, saved])?)
    }
    fn spill_failed(&self, _: Args<J>) -> JsResult<J> {
        self.receipt("toolOutputSpilled", &[("record", self.js.undefined())])
    }
    fn invoke_hook(&self, [callback, caller, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let signal = if j.is_undefined(&caller) {
            self.port("signal")?
        } else {
            caller
        };
        let timing = self.opt("context", "hookTiming")?;
        if j.is_undefined(&timing) {
            j.invoke(&callback, &j.undefined(), &[signal])
        } else {
            self.host("invokeTimedHook", &[signal, timing, callback])
        }
    }
    fn turn_issue(&self) -> JsResult<J> {
        let j = self.js;
        let host = self.host("events", &[])?;
        let [effect, context, snapshot] = j.read_slots(&self.state, ["effect", "context", "snapshot"])?;
        j.extend(
            &host,
            &[
                ("effect", effect),
                ("context", context),
                ("snapshot", snapshot),
                ("direct", self.port("direct")?),
                ("signal", self.port("signal")?),
                ("logger", self.port("loggerContext")?),
                ("invoke", bind_pair!(self, invoke_hook)?),
                ("entered", self.field("handles", "entered")?),
                ("deepFreeze", self.field("host", "deepFreeze")?),
            ],
        )?;
        let task = hooks::start(j, &j.array(&[j.undefined(), host])?)?;
        j.opt_call(&self.get("context")?, "releaseEvent", &[])?;
        self.put("complete", &j.get_static(&task, "complete")?)?;
        j.get_static(&task, "pending")
    }
    fn after_batch_call(&self, [signal, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        hooks::batch(
            j,
            &j.array(&[
                j.undefined(),
                self.get("handles")?,
                self.get("effect")?,
                self.get("calls")?,
                signal,
            ])?,
        )
    }
    fn after_batch_done(&self, [hook, ..]: Args<J>) -> JsResult<J> {
        let out = self.receipt("hookComplete", &[])?;
        if !self.js.is_undefined(&hook) {
            self.js.extend(&out, &[("hook", hook.clone())])?;
        }
        Ok(out)
    }
    fn checkpoint_issue(&self, model: bool) -> JsResult<J> {
        let j = self.js;
        if model {
            self.put("input", &self.request_input()?)?;
            self.put("complete", &bind_pair!(self, model_saved)?)?;
            self.put("reject", &bind_pair!(self, model_rejected)?)?;
            return self.invoke_hook([
                bind_pair!(self, model_hook)?,
                j.undefined(),
                j.undefined(),
                j.undefined(),
            ]);
        }
        let timers = self.port("timers")?;
        let get = j.get_static(&timers, "get")?;
        let timer = j
            .invoke(&get, &timers, &[self.argument("slot")?])
            .or_else(|e| j.member_failure(&get, "timers.get", e))?;
        self.put("timed", &j.boolean(j.truthy(&timer)))?;
        self.put("complete", &bind_pair!(self, tool_saved)?)?;
        self.put("reject", &bind_pair!(self, tool_rejected)?)?;
        if j.truthy(&timer) {
            let invoke = bind_pair!(self, tool_invoke)?;
            let stage = j.string("checkpoint");
            j.call_labeled(&timer, ("read", "timer.read"), &[invoke, j.undefined(), stage])
        } else {
            self.tool_invoke([self.port("signal")?, j.undefined(), j.undefined(), j.undefined()])
        }
    }
    fn tool_invoke(&self, [caller, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let resolve = self.live_method("Promise", "resolve")?;
        resolve(self.invoke_hook([bind_pair!(self, tool_hook)?, caller, j.undefined(), j.undefined()])?)
    }
    fn tool_hook(&self, [signal, ..]: Args<J>) -> JsResult<J> {
        self.checkpoint_hook(signal, false)
    }
    fn model_hook(&self, [signal, ..]: Args<J>) -> JsResult<J> {
        self.checkpoint_hook(signal, true)
    }
    fn checkpoint_hook(&self, signal: J::Value, model: bool) -> JsResult<J> {
        let j = self.js;
        let hooks = j.get_static(&self.port("direct")?, "hooks")?;
        let method = j.get_static(&hooks, "checkpoint")?;
        let (kind, key, value) = if model {
            ("before-model-request", "request", self.get("input")?)
        } else {
            (
                "before-tool-dispatch",
                "call",
                self.host("deepFreeze", &[self.argument("call")?])?,
            )
        };
        let input = j.record_static(&[
            ("kind", j.string(kind)),
            (key, value),
            ("snapshot", self.host("deepFreeze", &[self.get("snapshot")?])?),
            ("signal", signal),
        ])?;
        j.invoke(&method, &hooks, &[input])
            .or_else(|err| j.member_failure(&method, "direct.hooks.checkpoint", err))
    }
    fn model_saved(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        j.set_static(
            &self.parent("port")?,
            "checkpoint",
            &j.record_static(&[("id", self.get("id")?), ("input", self.get("input")?)])?,
        )?;
        self.receipt("checkpointModel", &[])
    }
    fn model_rejected(&self, [error, ..]: Args<J>) -> JsResult<J> {
        let diagnostic = crate::js_glue::tool_flow::diagnostic(self.js, &error, &self.get("host")?)?;
        let failure = self.host("messageOf", &[error])?;
        self.receipt("checkpointModel", &[("failure", failure), ("diagnostic", diagnostic)])
    }
    fn tool_saved(&self, [value, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let result = if j.truthy(&self.get("timed")?) {
            value
        } else {
            j.undefined()
        };
        capabilities::checkpoint(
            j,
            &j.array(&[
                j.undefined(),
                self.get("handles")?,
                self.get("effect")?,
                result,
                self.get("snapshot")?,
            ])?,
        )
    }
    fn tool_rejected(&self, [error, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        capabilities::checkpoint_failure(
            j,
            &j.array(&[
                j.undefined(),
                self.get("handles")?,
                self.get("effect")?,
                error,
                self.get("host")?,
            ])?,
        )
    }
}
