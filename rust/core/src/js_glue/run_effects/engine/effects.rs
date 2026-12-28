//! An issued batch can complete on the caller's stack. Only a hook timer
//! always schedules a reaction. An issued commit keeps its receipt on abort.
use super::super::{TEARDOWN_MS, hooks, resolver};
use super::{Args, EffectProfile, Js, JsResult, Run};
use crate::{model_limits::fits_default_model, run_engine::host_plan::ModelFacts};
impl<J: Js> Run<J> {
    pub(super) fn effects(&self, plan: &EffectProfile) -> JsResult<J> {
        let j = self.js;
        // Both private clock samplers are receiver-independent. Capture the
        // selected handle, not a trampoline that re-reads the run on every step.
        let sample = if plan.measure {
            self.field("work", "sample")?
        } else {
            self.field("host", "runStamp")?
        };
        self.host(
            "effectView",
            &[
                self.state.clone(),
                self.model_host(plan.model.as_ref())?,
                sample,
                super::publication::classifier(j)?,
                j.boolean(!plan.measure),
            ],
        )
    }
    pub(super) fn interrupt_model(&self, [stamp, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let timeout = self.option("modelTeardownMs", j.number(TEARDOWN_MS))?;
        self.interrupt([stamp, timeout, j.undefined(), j.undefined()])
    }
    fn model_host(&self, facts: Option<&ModelFacts>) -> JsResult<J> {
        let j = self.js;
        let Some(facts) = facts else {
            return Ok(j.undefined());
        };
        let on = |fact| if fact { j.boolean(true) } else { j.undefined() };
        j.record_static(&[
            ("accounting", on(facts.accounting)),
            ("native", on(facts.native)),
            ("report", on(facts.report)),
            ("policy", on(facts.policy)),
            ("observer", on(facts.observer)),
            ("checked", on(facts.limited && self.needs_checks()?)),
        ])
    }
    /// An adapter without model metadata can only refuse a call for its output
    /// limit or for an input policy that isn't one of the two public values.
    fn needs_checks(&self) -> JsResult<J, bool> {
        let j = self.js;
        let [tokens, window, image, document] = j.read_slots(
            &self.get("request")?,
            ["maxTokens", "contextWindow", "imagePolicy", "documentPolicy"],
        )?;
        let unknown = |policy: &J::Value| {
            !j.is_undefined(policy) && !matches!(j.text(policy).as_deref(), Some("strict" | "project"))
        };
        let refused = !j.nullish(&tokens) && !fits_default_model(j.numeric(&tokens), j.numeric(&window));
        Ok(refused || unknown(&image) || unknown(&document))
    }
    pub(super) fn estimate(&self, [input, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        super::super::estimate::estimate(
            j,
            &j.array(&[
                j.undefined(),
                self.parent("direct")?,
                self.state.clone(),
                input,
                self.get("runSignal")?,
                self.field("host", "estimatorPorts")?,
            ])?,
        )
    }
    pub(super) fn mark_abort(&self, [effects, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let flag = j.truthy(&self.get("hasEntered")?)
            && j.truthy(&self.field("runSignal", "aborted")?)
            && !j.truthy(&self.get("openedModel")?)
            && j.numeric(&j.get_static(&effects, "length")?) == Some(1.0)
            && j.equal(
                &j.opt_get_static(&j.get_static(&effects, "0")?, "kind")?,
                &j.string("beforeStep"),
            );
        self.put("abortedBeforeModelDispatch", &j.boolean(flag))?;
        Ok(j.boolean(flag))
    }
    pub(super) fn retire(&self, [slots, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if !j.is_undefined(&slots) {
            for slot in j.elements(&slots)? {
                self.expire(slot)?;
            }
        }
        Ok(j.undefined())
    }
    pub(super) fn expire(&self, slot: J::Value) -> JsResult<J, ()> {
        self.lease("retireTimer", std::slice::from_ref(&slot))?;
        self.lease("forget", &[slot])?;
        Ok(())
    }
    /// The consumer gets the events of a step before work that it may want to stop.
    pub(super) fn resume_effects(&self, [effects, apply, context, rest]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let [listen, late] = [self.direct("listen")?, j.opt_get_static(&context, "heard")?];
        if j.is_undefined(&listen) || j.is_undefined(&late) {
            return self.deliver_effects([effects, apply, context, rest]);
        }
        let heard = j.invoke(&listen, &j.undefined(), &[late])?;
        self.child(&[("effects", effects), ("apply", apply), ("context", context)])?
            .resume(heard, |run, _| {
                let [effects, apply, context] = run.js.read_slots(&run.state, ["effects", "apply", "context"])?;
                let apply = run.after_announcement(&effects, &context, apply)?;
                run.deliver_effects([effects, apply, context, run.js.undefined()])
            })
    }
    fn deliver_effects(&self, [effects, apply, context, _]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let first = j.get_static(&effects, "0")?;
        let plan = j.opt_get_static(&j.opt_get_static(&context, "step")?, "plan")?;
        if j.equal(&plan, &j.string("commit")) && !j.is_undefined(&first) {
            let reply = self.perform([first, context, j.undefined(), j.undefined()])?;
            return self.child(&[("apply", apply)])?.resume(reply, Self::commit);
        }
        let mut signal = self.get("runSignal")?;
        let aborted = j.truthy(&j.get_static(&signal, "aborted")?);
        if aborted && j.equal(&plan, &j.string("cleanup")) {
            signal = j.get_static(&j.new_instance("AbortController", &[])?, "signal")?;
        }
        // The hook after a tool batch hears about the abort that cut off the batch.
        let late = j.equal(&plan, &j.string("late"))
            || (aborted
                && !j.is_undefined(&j.opt_get_static(&context, "heard")?)
                && j.equal(&j.opt_get_static(&first, "kind")?, &j.string("afterToolBatch")));
        let marks = self.get("marks")?;
        for mark in ["threw", "reached"] {
            j.write_slot(&marks, mark, &j.boolean(false))?;
        }
        if late && !j.equal(&j.get_static(&first, "kind")?, &j.string("afterToolBatch")) {
            return self.deliver_late(first, apply, context);
        }
        let timed = !j.is_undefined(&j.opt_get_static(&context, "hookTiming")?);
        if timed || late {
            if timed
                && (j.is_undefined(&first)
                    || j.numeric(&j.get_static(&effects, "length")?) != Some(1.0)
                    || !j.equal(
                        &j.get_static(&first, "id")?,
                        &j.get_static(&j.get_static(&context, "hookTiming")?, "id")?,
                    ))
            {
                return Err(j.error("Error", "Invalid hook timer effect"));
            }
            if !late && j.truthy(&j.get_static(&signal, "aborted")?) {
                return j.invoke(&apply, &j.undefined(), &[j.undefined()]);
            }
            let task = j.call_static(
                &j.global_value("Promise")?,
                "resolve",
                &[self.perform([first.clone(), context, j.undefined(), j.undefined()])?],
            )?;
            let next = self
                .child(&[("apply", apply), ("activeSignal", signal), ("effect", first)])?
                .bind(Self::hook_reply)?;
            return j.call_static(&task, "then", &[next]);
        }
        self.host("applyEffects", &[signal, effects, self.get("perform")?, apply, context])
    }
    /// A callback hears of a call that the abort cut off, once the body of that call has ended.
    /// Its reply goes back like any other.
    fn deliver_late(&self, effect: J::Value, apply: J::Value, context: J::Value) -> JsResult<J> {
        let ended = self.linger_for(super::linger::EXECUTION, effect.clone(), &self.js.array(&[])?)?;
        self.child(&[("effect", effect), ("apply", apply), ("context", context)])?
            .resume(ended, |run, _| {
                let [effect, context] = run.js.read_slots(&run.state, ["effect", "context"])?;
                let reply = run.perform([effect, context, run.js.undefined(), run.js.undefined()])?;
                run.resume(reply, Self::commit)
            })
    }
    fn commit(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        self.call("apply", &[self.js.array(&[reply])?])
    }
    fn hook_reply(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let aborted = j.truthy(&self.field("activeSignal", "aborted")?);
        let marks = self.get("marks")?;
        let failed = j.equal(&j.get_static(&reply, "kind")?, &j.string("failure"));
        if aborted && failed && !j.truthy(&j.get_static(&marks, "reached")?) {
            // The hooks behind this callback do not start.
            j.write_slot(&marks, "threw", &j.boolean(true))?;
        }
        // The turn goes on after an error of onRequestError. Its own abort ends the turn.
        let ends_turn = !j.equal(&self.field("effect", "kind")?, &j.string("requestError"));
        let deaf = aborted
            && ends_turn
            && j.equal(&j.get_static(&reply, "kind")?, &j.string("failure"))
            && j.equal(
                &j.get_static(&j.get_static(&reply, "diagnostic")?, "code")?,
                &j.string("HOOK_TEARDOWN_TIMEOUT"),
            );
        if deaf {
            j.set_static(&reply, "aborted", &j.boolean(true))?;
        }
        let result = if !aborted || deaf {
            j.array(&[reply])?
        } else if !failed && j.equal(&j.get_static(&reply, "kind")?, &j.string("stepDecision")) {
            // The hook returned before the stop reached its receipt.
            j.null()
        } else {
            j.undefined()
        };
        self.call("apply", &[result])
    }
    // The scheduler owns the wave boundary. Never collect handles for later
    // rows up front: a synchronous callback can replace a catalog entry.
    pub(super) fn issue_wave(&self, [effects, context, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let len = j.numeric(&j.get_object_static(&effects, "length")?).unwrap_or_default();
        let mut replies = Vec::new();
        let mut batch = None;
        let mut index = 0_u32;
        while f64::from(index) < len {
            let effect = if index == 0 {
                j.get_object_static(&effects, "0")?
            } else {
                j.get(&effects, &index.to_string())?
            };
            replies.push(self.issue_row(effect, context.clone(), &mut batch)?);
            index += 1;
        }
        j.array(&replies)
    }
    pub(super) fn perform(&self, [effect, context, ..]: Args<J>) -> JsResult<J> {
        self.issue_row(effect, context, &mut None)
    }
    fn issue_row(
        &self,
        effect: J::Value,
        context: J::Value,
        batch: &mut Option<super::tools::Batch<J>>,
    ) -> JsResult<J> {
        let j = self.js;
        match self.issue(&effect, context, batch) {
            Ok(value) => Ok(value),
            Err(error) => {
                *batch = None;
                let cause = j.caught(error)?;
                self.failed([j.get_static(&effect, "id")?, cause, j.undefined(), j.undefined()])
            }
        }
    }
    fn issue(&self, effect: &J::Value, context: J::Value, batch: &mut Option<super::tools::Batch<J>>) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let policy = j.truthy(&self.get("policy")?);
        if policy {
            *batch = None;
        }
        if policy
            && !matches!(
                j.text(&get("kind")?).as_deref(),
                Some("toolPolicy" | "lifecycleAdmission")
            )
        {
            self.close_policy()?;
            self.put("policy", &j.undefined())?;
            self.put("issueCapability", &self.field("capabilities", "perform")?)?;
        }
        let kind = j.text(&get("kind")?);
        if kind.as_deref() == Some("executeTool") && !policy {
            return self.execute((effect, true), batch);
        }
        *batch = None;
        match kind.as_deref() {
            Some("resolveProgramContexts") => j.record_static(&[
                ("kind", j.string("programContextsResolved")),
                ("id", get("id")?),
                (
                    "replies",
                    self.host(
                        "resolveProgramContexts",
                        &[
                            get("requests")?,
                            self.get("tools")?,
                            j.array(&[
                                self.field("leases", "executionHost")?,
                                j.opt_get_static(&self.get("logContext")?, "logger")?,
                                self.field("host", "messageOf")?,
                            ])?,
                        ],
                    )?,
                ),
            ]),
            Some("resolveContext") => self.resolve_section(effect, &context),
            Some("terminalRecovery" | "validateOutput" | "finalPrompt" | "finalConfirmed") => {
                hooks::immediate(j, &j.array(&[j.undefined(), effect.clone(), self.parent("direct")?])?)
            }
            Some("prepareTool") => self.prepare(effect),
            Some("toolPolicy") => self.policy_wave(effect),
            Some("toolAfter") => self.after(effect),
            Some("toolPolicyAbort") => Err(j.throw(j.call_static(
                &self.field("host", "ToolError")?,
                "fatal",
                &[get("message")?, get("code")?],
            )?)),
            Some("startTool") => self.start_tool(effect, context),
            kind => self.issue_host(effect, context, kind),
        }
    }
    fn resolve_section(&self, effect: &J::Value, context: &J::Value) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let request = get("request")?;
        let scope = self.direct("contextScope")?;
        let sections = self.direct("contextSections")?;
        let index = j.get_static(&request, "section")?;
        // Resolvers for one step share the touches, even when one mutates them.
        if j.equal(&index, &j.number(0.0)) {
            self.put("sectionTouches", &j.get_static(&request, "touches")?)?;
        } else {
            j.set_static(&request, "touches", &self.get("sectionTouches")?)?;
        }
        let section = if j.nullish(&sections) {
            j.undefined()
        } else {
            self.index(&sections, index)?
        };
        resolver::resolve(
            j,
            &j.array(&[
                j.undefined(),
                request,
                scope,
                self.get("runSignal")?,
                self.field("host", "deepFreeze")?,
                section,
                self.field("host", "performWire")?,
                get("id")?,
                self.field("leases", "executionHost")?,
                j.opt_get_static(&self.get("logContext")?, "logger")?,
                j.opt_get_static(context, "hookTiming")?,
                self.field("host", "invokeTimedHook")?,
                self.field("host", "messageOf")?,
            ])?,
        )
    }
    fn issue_host(&self, effect: &J::Value, context: J::Value, kind: Option<&str>) -> JsResult<J> {
        let j = self.js;
        let mut signal = self.get("runSignal")?;
        if kind == Some("lifecycleAdmission")
            && j.truthy(&j.get_static(&signal, "aborted")?)
            && j.equal(
                &j.opt_get_static(&j.opt_get_static(&context, "step")?, "plan")?,
                &j.string("cleanup"),
            )
        {
            signal = j.get_static(&j.new_instance("AbortController", &[])?, "signal")?;
        }
        match kind {
            Some("lifecycleAdmission") => self.host(
                "admitLifecycle",
                &[
                    effect.clone(),
                    self.parent("direct")?,
                    signal,
                    context,
                    self.get("failed")?,
                    self.before_prompt(effect)?,
                ],
            ),
            Some("memoryStore") => {
                let store = self.direct("memoryStore")?;
                let logger = j.opt_get_static(&self.get("logContext")?, "logger")?;
                if j.is_undefined(&store) || j.is_undefined(&logger) {
                    return Err(j.error("Error", "Missing memory store capability"));
                }
                self.host("performMemoryStore", &[effect.clone(), store, signal, logger])
            }
            Some("captureModelCatalog") => self.catalog(effect),
            Some("prepareToolSources") => self.prepare_sources(effect),
            Some(kind @ ("executeTool" | "execute")) => self.execute((effect, kind == "executeTool"), &mut None),
            Some("settleTools") => self.settle(effect, j.get_static(effect, "slots")?),
            _ => j.call_static(&self.get("capabilities")?, "perform", &[effect.clone(), context]),
        }
    }
}
