//! Tool issue and resume. A prepared argument is a live capability. Retire it
//! only after the scheduler has committed to the body or the review wave.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::tool_flow::{self, batch};
pub(super) struct Batch<J: Js> {
    tools: J::Value,
    leases: J::Value,
    parse: J::Value,
    host: J::Value,
}
impl<J: Js> Run<J> {
    /// `indexed` says that the effect names its tool by the place in the catalog.
    pub(super) fn execute(&self, (effect, indexed): (&J::Value, bool), batch: &mut Option<Batch<J>>) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let result = if indexed && j.is_undefined(&self.get("work")?) {
            // Use the captured Reflect.get for the current catalog, as on the instrumented path.
            let tools = self.get("tools")?;
            let leases = self.get("leases")?;
            if batch
                .as_ref()
                .is_some_and(|b| !j.equal(&b.tools, &tools) || !j.equal(&b.leases, &leases))
            {
                *batch = None;
            }
            let active = if let Some(active) = batch {
                active
            } else {
                let [parse, host] = j.read_slots(&leases, ["parseJson", "executionHost"])?;
                batch.insert(Batch {
                    tools,
                    leases,
                    parse,
                    host,
                })
            };
            let definition = self.index(&active.tools, get("tool")?)?;
            let result = crate::js_glue::tool_flow::leases::packet(
                j,
                effect,
                definition,
                [active.leases.clone(), active.parse.clone(), active.host.clone()],
            )?;
            if !j.is_undefined(&j.get_object_static(&active.leases, "programs")?) {
                *batch = None;
            }
            use crate::js_glue::tool_flow::leases::Launch;
            match result {
                Launch::Ready(value) => {
                    return j.record_static(&[
                        ("kind", j.string("tool")),
                        ("id", j.get_object_static(effect, "id")?),
                        ("result", value),
                    ]);
                }
                Launch::Receipt(value) => value,
            }
        } else {
            *batch = None;
            self.instrumented_launch(effect, indexed)?
        };
        if j.is_instance(&result, &j.global_value("Promise")?)? {
            let next = self
                .child(&[("effect", effect.clone())])?
                .bind(|s, [receipt, ..]| s.executed(&s.get("effect")?, receipt))?;
            j.call_static(&result, "then", &[next])
        } else {
            self.executed(effect, result)
        }
    }
    fn instrumented_launch(&self, effect: &J::Value, indexed: bool) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let definition = if indexed {
            self.index(&self.get("tools")?, get("tool")?)?
        } else {
            let find = self.child(&[("effect", effect.clone())])?.bind(|s, [tool, ..]| {
                let j = s.js;
                Ok(j.boolean(j.equal(
                    &j.get_static(&tool, "name")?,
                    &j.get_static(&s.field("effect", "call")?, "toolName")?,
                )))
            })?;
            j.call_static(&self.get("tools")?, "find", &[find])?
        };
        let tool =
            crate::js_glue::tool_flow::prepare_call(j, [get("call")?, definition, self.field("host", "parseJson")?])?;
        if !indexed || j.has(&tool, "error")? {
            return self.launch(effect, tool);
        }
        let op = self.child(&[("tool", tool.clone()), ("effect", effect.clone())])?;
        op.measured(&get("slot")?, &tool, |s, _| s.launch(&s.get("effect")?, s.get("tool")?))
    }
    fn launch(&self, effect: &J::Value, tool: J::Value) -> JsResult<J> {
        let [turn, step] = self.js.read_slots(effect, ["turn", "step"])?;
        self.lease("launchTool", &[tool, turn, step, self.lease("toolSignal", &[])?])
    }
    fn executed(&self, effect: &J::Value, receipt: J::Value) -> JsResult<J> {
        let j = self.js;
        if j.equal(&j.get_static(&receipt, "kind")?, &j.string("result")) {
            return j.record_static(&[
                ("kind", j.string("tool")),
                ("id", j.get_object_static(effect, "id")?),
                ("result", j.get_static(&receipt, "result")?),
            ]);
        }
        if !crate::js_glue::tool_flow::fatal(j, &receipt)? {
            let result = j.record_static(&[("error", j.get_static(&receipt, "failure")?)])?;
            return j.record_static(&[
                ("kind", j.string("tool")),
                ("id", j.get_object_static(effect, "id")?),
                ("result", result),
            ]);
        }
        j.record_static(&[
            ("kind", j.string("failure")),
            ("id", j.get_object_static(effect, "id")?),
            ("error", j.get_static(&receipt, "error")?),
            ("diagnostic", j.get_static(&receipt, "diagnostic")?),
            ("callId", j.get_static(&j.get_object_static(effect, "call")?, "callId")?),
        ])
    }
    fn definition(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let registered = self.index(&self.get("tools")?, j.get_static(effect, "tool")?)?;
        let name = || j.get_static(&j.get_static(effect, "call")?, "toolName");
        if j.equal(&j.opt_get_static(&registered, "name")?, &name()?) {
            return Ok(registered);
        }
        let managed = self.direct("managedControl")?;
        if !j.nullish(&managed) {
            let control = j.invoke(&managed, &self.parent("direct")?, &[name()?])?;
            if !j.nullish(&control) {
                return Ok(control);
            }
        }
        crate::js_glue::tool_flow::control::tool(j, &name()?)
    }
    pub(super) fn prepare(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let definition = self.definition(effect)?;
        let [slot, turn, step] = j.read_slots(effect, ["slot", "turn", "step"])?;
        self.arm_timer(effect, &slot, &definition)?;
        let tool =
            crate::js_glue::tool_flow::prepare_call(j, [get("call")?, definition, self.field("host", "parseJson")?])?;
        if j.has(&tool, "error")? {
            return j.record_static(&[
                ("kind", j.string("toolPrepared")),
                ("id", get("id")?),
                (
                    "preparation",
                    j.record_static(&[("kind", j.string("failed")), ("error", j.get_static(&tool, "error")?)])?,
                ),
            ]);
        }
        self.lease("forget", std::slice::from_ref(&slot))?;
        let context = self.host("toolContext", &[self.get("logContext")?, get("call")?])?;
        j.set_static(&context, "turn", &turn)?;
        j.set_static(&context, "step", &step)?;
        let mut signal = j.opt_get_static(&self.timer(&slot)?, "signal")?;
        if j.nullish(&signal) {
            signal = self.lease("toolSignal", &[])?;
        }
        j.set_static(&context, "signal", &signal)?;
        for k in ["tool", "args"] {
            j.set_static(&context, k, &j.get_static(&tool, k)?)?;
        }
        let mode = self.mode(&context, &tool)?;
        if j.truthy(&get("exclusiveProgram")?)
            && (j.equal(&mode, &j.boolean(false)) || j.equal(&mode, &j.string("exclusive")))
        {
            return self.exclusive(effect, slot, (tool, &context));
        }
        let name = j.get_static(&get("call")?, "toolName")?;
        j.call_static(&self.field("leases", "names")?, "set", &[slot.clone(), name])?;
        let args = self.lease(
            "store",
            &[j.record_static(&[("tool", tool), ("context", context), ("slot", slot)])?],
        )?;
        j.record_static(&[
            ("kind", j.string("toolPrepared")),
            ("id", get("id")?),
            (
                "preparation",
                j.record_static(&[("kind", j.string("ready")), ("args", args), ("mode", mode)])?,
            ),
        ])
    }
    fn arm_timer(&self, effect: &J::Value, slot: &J::Value, definition: &J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        self.lease("retireTimer", std::slice::from_ref(slot))?;
        if !j.is_undefined(&get("pipeline")?) && !j.is_undefined(definition) {
            let timer = self.host(
                "runPipelineTimer",
                &[
                    j.get_static(&get("pipeline")?, "milliseconds")?,
                    self.lease("toolSignal", &[])?,
                    j.get_static(definition, "name")?,
                    self.teardown()?,
                ],
            )?;
            j.call_static(&self.field("leases", "timers")?, "set", &[slot.clone(), timer])?;
        }
        Ok(())
    }
    fn rewrites(&self, [policy, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        // int32y run-engine-effects.ts:158
        let result = j.opt_call_labeled(
            &policy,
            ("rewritesArguments", "policy.rewritesArguments"),
            &[self.get("toolContext")?],
        )?;
        if j.nullish(&result) {
            Ok(j.boolean(!j.is_undefined(&j.get_static(&policy, "permission")?)))
        } else {
            Ok(result)
        }
    }
    fn mode(&self, context: &J::Value, tool: &J::Value) -> JsResult<J> {
        let j = self.js;
        let policies = self.direct("policies")?;
        if !j.nullish(&policies) {
            let rewrite = self.child(&[("toolContext", context.clone())])?.bind(Self::rewrites)?;
            if j.truthy(&j.call_static(&policies, "some", &[rewrite])?) {
                return Ok(j.boolean(false));
            }
        }
        let args = j.read_slots(tool, ["tool", "args"])?;
        let mode = self.get("catalogMode")?;
        if !j.nullish(&mode) {
            let value = j.invoke(&mode, &j.undefined(), &args)?;
            if !j.nullish(&value) {
                return Ok(value);
            }
        }
        let [tool, args] = args;
        crate::js_glue::tool_flow::classify(j, [tool, args, j.undefined()])
    }
    fn exclusive(&self, effect: &J::Value, slot: J::Value, (tool, context): (J::Value, &J::Value)) -> JsResult<J> {
        let j = self.js;
        let binding = j.opt_get_static(&self.direct("programHost")?, "binding")?;
        if !j.truthy(&j.opt_get_static(&binding, "openExclusiveProgram")?) {
            return Err(j.error("Error", "Missing program capability"));
        }
        let port = j.parse(j.call_static(&binding, "openExclusiveProgram", &[j.get_static(effect, "id")?])?)?;
        let task = if j.equal(&j.get_static(&port, "kind")?, &j.string("rejected")) {
            let error = j.record_static(&[
                ("code", j.get_static(&port, "code")?),
                ("message", j.get_static(&port, "message")?),
            ])?;
            let result = j.record_static(&[("admitted", j.boolean(false)), ("error", error)])?;
            j.record_static(&[("kind", j.string("result")), ("result", result)])?
        } else {
            let name = j.get_static(&j.get_static(&tool, "tool")?, "name")?;
            j.call_static(&self.field("leases", "names")?, "set", &[slot.clone(), name])?;
            self.connect(effect, port, (&tool, j.undefined()))?;
            self.lease(
                "launchTool",
                &[
                    tool,
                    j.get_static(context, "turn")?,
                    j.get_static(context, "step")?,
                    j.get_static(context, "signal")?,
                ],
            )?
        };
        let task = self.joined(&slot, task)?;
        j.call_static(&self.field("leases", "started")?, "set", &[slot.clone(), task])?;
        self.settle(effect, j.array(&[slot])?)
    }
    pub(super) fn policy_wave(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let port = self.open_policy(j.get_static(effect, "slot")?)?;
        // With no pipeline deadline the scheduler's packet is complete.
        // Reuse the registered port instead of binding two wave callbacks.
        self.ensure_batch()?;
        if j.is_undefined(&self.timer(&j.get_object_static(effect, "slot")?)?) {
            return j.call_static(&port, "packet", std::slice::from_ref(effect));
        }
        let op = self.child(&[("effect", effect.clone()), ("port", port.clone())])?;
        self.tool_wave(
            effect,
            op.bind(|s, _| {
                s.js.call_static(&s.parent("port")?, "perform", &[s.field("effect", "actions")?])
            })?,
            (
                op.bind(|s, [receipts, ..]| {
                    let j = s.js;
                    j.record_static(&[
                        ("kind", j.string("toolPolicy")),
                        ("id", s.field("effect", "id")?),
                        ("receipts", receipts),
                    ])
                })?,
                j.get_static(&port, "close")?,
            ),
        )
    }
    pub(super) fn after(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let cut = j.truthy(&j.get_static(effect, "cut")?);
        let [slot, id] = j.read_slots(effect, ["slot", "id"])?;
        if !cut && self.is_late(&slot)? {
            self.lease("retireTimer", &[slot])?;
            return j.record_static(&[
                ("kind", j.string("toolDeadline")),
                ("id", id),
                ("unheard", j.boolean(true)),
            ]);
        }
        let cap = self.lease("capability", &[j.get_static(effect, "args")?])?;
        let context = j.get_static(&cap, "context")?;
        let start = j.get_static(&cap, "startedAt")?;
        let metadata = j.get_static(&cap, "metadata")?;
        self.lease("forget", &[slot])?;
        let mut result = j.get_static(effect, "result")?;
        let live = j.get_static(&cap, "reviewResult")?;
        if !cut && !j.is_undefined(&live) {
            result = live;
        } else if !j.is_undefined(&metadata) {
            result = self.copy(result, &[("meta", metadata)])?;
        }
        let op = self.child(&[
            ("effect", effect.clone()),
            ("toolContext", context),
            ("start", start),
            ("result", result),
        ])?;
        self.tool_wave(
            effect,
            op.bind(if cut { Self::review_cut } else { Self::review })?,
            (op.bind(Self::reviewed)?, j.undefined()),
        )
    }
    fn review(&self, _: Args<J>) -> JsResult<J> {
        self.host(
            "reviewEffects",
            &[
                self.field("effect", "policies")?,
                self.get("result")?,
                self.get("toolContext")?,
                self.policies()?,
                self.get("fault")?,
                self.field("effect", "hook")?,
                self.get("resultWave")?,
                self.get("start")?,
            ],
        )
    }
    fn reviewed(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let out = j.record_static(&[("kind", j.string("toolAfter")), ("id", self.field("effect", "id")?)])?;
        j.spread(&out, reply)?;
        Ok(out)
    }
    /// The callback did not end within its time.
    pub(super) fn unfinished(&self, [error, ..]: Args<J>) -> JsResult<J> {
        let fault = self
            .js
            .call_static(&self.field("leases", "executionHost")?, "fault", &[error])?;
        let review = self
            .js
            .record_static(&[("review", tool_flow::refusal(self.js, &fault)?)])?;
        self.reviewed([review, self.js.undefined(), self.js.undefined(), self.js.undefined()])
    }
    /// The batch or the time of the call ends, so a callback gets only the time of its cleanup.
    fn review_cut(&self, args: Args<J>) -> JsResult<J> {
        let signal = self.js.get_static(&self.get("toolContext")?, "signal")?;
        if !self.js.truthy(&self.js.get_static(&signal, "aborted")?) {
            batch::cut(self.js, &self.state)?;
        }
        let review = self.review(args)?;
        let settled = self.host("settlesWithin", &[review.clone(), self.teardown()?])?;
        self.child(&[("review", review)])?
            .resume(settled, |run, [settled, ..]| {
                let j = run.js;
                if j.truthy(&settled) {
                    return run.get("review");
                }
                let name = j.get_static(&run.get("toolContext")?, "toolName")?;
                let stage = j.string(super::linger::FINALIZATION);
                let reason = j.get_static(&j.get_static(&run.get("toolContext")?, "signal")?, "reason")?;
                let error = run.host("stageTeardown", &[run.teardown()?, name, stage, reason])?;
                let fault = j.call_static(&run.field("leases", "executionHost")?, "fault", &[error])?;
                j.record_static(&[("review", tool_flow::refusal(j, &fault)?)])
            })
    }
}
