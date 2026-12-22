//! An issued batch can complete on the caller's stack. Only a hook timer
//! always schedules a reaction. An issued commit keeps its receipt on abort.
use super::super::{hooks, resolver};
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn effects(&self) -> JsResult<J> {
        let j = self.js;
        self.put("abortedBeforeModelDispatch", &j.boolean(false))?;
        let perform = bind_pair!(self, perform)?;
        self.put("perform", &perform)?;
        let data = j.record_static(&[
            ("errors", self.get("errors")?),
            ("reports", self.get("reports")?),
            ("perform", perform),
            ("signal", self.get("runSignal")?),
            ("observer", self.get("observer")?),
            ("bindRunLogger", self.get("bindRunLogger")?),
            ("publishDetached", bind_pair!(self, detached)?),
            ("modelHost", self.model_host()?),
            ("stamp", self.clock_sample()?),
            ("publicationScope", super::publication::classifier(j)?),
            ("beginObservationScope", self.field("model", "beginObservationScope")?),
            ("takeObservationReceipt", self.field("model", "takeObservationReceipt")?),
            ("estimateUsage", bind_pair!(self, estimate)?),
            ("resume", self.bind(Self::resume_effects)?),
            (
                "takeBackground",
                self.bind(|s, _| {
                    let owner = s.direct("lifecycle")?;
                    if s.js.nullish(&owner) {
                        Ok(s.js.undefined())
                    } else {
                        s.js.call_static(&owner, "drain", &[])
                    }
                })?,
            ),
            ("projectProgramTools", bind_pair!(self, project)?),
            ("retireToolTimers", bind_pair!(self, retire)?),
            ("markModelDispatchAbort", bind_pair!(self, mark_abort)?),
        ])?;
        self.host("effectView", &[data.clone(), self.state.clone()])?;
        j.set_static(
            &data,
            "interruptedModel",
            &self.bind(|s, [stamp, ..]| {
                s.js.call_static(
                    &s.get("model")?,
                    "interrupted",
                    &[
                        stamp,
                        s.option("modelTeardownMs", s.field("host", "defaultTeardownMs")?)?,
                    ],
                )
            })?,
        )?;
        j.set_static(&data, "close", &bind_pair!(self, close_ports)?)?;
        Ok(data)
    }
    fn model_host(&self) -> JsResult<J> {
        let j = self.js;
        let direct = self.get("direct")?;
        if j.is_undefined(&direct) {
            return Ok(j.undefined());
        }
        let [native, report, policy, observer] = j.read_slots(
            &direct,
            ["hasNativeTools", "requiresReport", "usagePolicy", "observation"],
        )?;
        let present = |value: &J::Value| {
            if j.is_undefined(value) {
                j.undefined()
            } else {
                j.boolean(true)
            }
        };
        let enabled = |value: J::Value| {
            if j.truthy(&value) { value } else { j.undefined() }
        };
        j.record_static(&[
            ("accounting", present(&self.get("record")?)),
            ("native", enabled(native)),
            ("report", enabled(report)),
            ("policy", present(&policy)),
            ("observer", present(&observer)),
        ])
    }
    // Both private clock samplers are receiver-independent. Capture the
    // selected handle, not a trampoline that re-reads the run on every step.
    fn clock_sample(&self) -> JsResult<J> {
        let j = self.js;
        let work = self.get("work")?;
        if j.nullish(&work) {
            self.field("host", "runStamp")
        } else {
            j.get_static(&work, "sample")
        }
    }
    fn estimate(&self, [input, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        hooks::estimate(
            j,
            &j.array(&[
                j.undefined(),
                self.get("direct")?,
                self.get("model")?,
                input,
                self.get("runSignal")?,
                self.field("host", "estimatorPorts")?,
            ])?,
        )
    }
    fn mark_abort(&self, [effects, ..]: Args<J>) -> JsResult<J> {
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
    fn retire(&self, [slots, ..]: Args<J>) -> JsResult<J> {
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
    fn resume_effects(&self, [effects, apply, context, _]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let first = j.get_static(&effects, "0")?;
        let plan = j.opt_get_static(&j.opt_get_static(&context, "step")?, "plan")?;
        if j.equal(&plan, &j.string("commit")) && !j.is_undefined(&first) {
            let reply = self.perform([first, context, j.undefined(), j.undefined()])?;
            return self.child(&[("apply", apply)])?.resume(reply, Self::commit);
        }
        let mut signal = self.get("runSignal")?;
        if j.truthy(&j.get_static(&signal, "aborted")?) && j.equal(&plan, &j.string("cleanup")) {
            signal = j.get_static(&j.new_instance("AbortController", &[])?, "signal")?;
        }
        if !j.is_undefined(&j.opt_get_static(&context, "hookTiming")?) {
            if j.is_undefined(&first)
                || j.numeric(&j.get_static(&effects, "length")?) != Some(1.0)
                || !j.equal(
                    &j.get_static(&first, "id")?,
                    &j.get_static(&j.get_static(&context, "hookTiming")?, "id")?,
                )
            {
                return Err(j.error("Error", "Invalid hook timer effect"));
            }
            if j.truthy(&j.get_static(&signal, "aborted")?) {
                return j.invoke(&apply, &j.undefined(), &[j.undefined()]);
            }
            let task = j.call_static(
                &j.global_value("Promise")?,
                "resolve",
                &[self.perform([first, context, j.undefined(), j.undefined()])?],
            )?;
            let next = self
                .child(&[("apply", apply), ("activeSignal", signal)])?
                .bind(Self::hook_reply)?;
            return j.call_static(&task, "then", &[next]);
        }
        self.host("applyEffects", &[signal, effects, self.get("perform")?, apply, context])
    }
    fn commit(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        self.call("apply", &[self.js.array(&[reply])?])
    }
    fn hook_reply(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let discard = j.truthy(&self.field("activeSignal", "aborted")?)
            && !(j.equal(&j.get_static(&reply, "kind")?, &j.string("failure"))
                && j.equal(
                    &j.get_static(&j.get_static(&reply, "diagnostic")?, "code")?,
                    &j.string("HOOK_TEARDOWN_TIMEOUT"),
                ));
        self.call("apply", &[if discard { j.undefined() } else { j.array(&[reply])? }])
    }
    fn perform(&self, [effect, context, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        match self.issue(&effect, context) {
            Ok(value) => Ok(value),
            Err(error) => {
                let cause = j.caught(error)?;
                self.failed([j.get_static(&effect, "id")?, cause, j.undefined(), j.undefined()])
            }
        }
    }
    fn issue(&self, effect: &J::Value, context: J::Value) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        if j.truthy(&self.get("policy")?)
            && !matches!(
                j.text(&get("kind")?).as_deref(),
                Some("toolPolicy" | "lifecycleAdmission")
            )
        {
            self.close_policy()?;
            self.put("policy", &j.undefined())?;
            self.put("issueCapability", &self.field("capabilities", "perform")?)?;
        }
        match j.text(&get("kind")?).as_deref() {
            Some("resolveProgramContexts") => j.record_static(&[
                ("kind", j.string("programContextsResolved")),
                ("id", get("id")?),
                (
                    "replies",
                    self.host("resolveProgramContexts", &[get("requests")?, self.get("tools")?])?,
                ),
            ]),
            Some("resolveContext") => self.resolve_section(effect, self.get("runSignal")?),
            Some("terminalRecovery" | "validateOutput") => {
                hooks::immediate(j, &j.array(&[j.undefined(), effect.clone(), self.get("direct")?])?)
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
    fn resolve_section(&self, effect: &J::Value, signal: J::Value) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let request = get("request")?;
        let scope = self.direct("contextScope")?;
        let sections = self.direct("contextSections")?;
        let section = if j.nullish(&sections) {
            j.undefined()
        } else {
            self.index(&sections, j.get_static(&get("request")?, "section")?)?
        };
        resolver::resolve(
            j,
            &j.array(&[
                j.undefined(),
                request,
                scope,
                signal,
                self.field("host", "deepFreeze")?,
                section,
                self.field("host", "performWire")?,
                get("id")?,
            ])?,
        )
    }
    fn issue_host(&self, effect: &J::Value, context: J::Value, kind: Option<&str>) -> JsResult<J> {
        let j = self.js;
        let signal = self.get("runSignal")?;
        match kind {
            Some("lifecycleAdmission") => self.host(
                "admitLifecycle",
                &[
                    effect.clone(),
                    self.get("direct")?,
                    signal,
                    context,
                    self.get("failed")?,
                ],
            ),
            Some("memoryStore") => {
                let store = self.direct("memoryStore")?;
                let logger = j.opt_get_static(&self.call("callbacks", &[])?, "logger")?;
                if j.is_undefined(&store) || j.is_undefined(&logger) {
                    return Err(j.error("Error", "Missing memory store capability"));
                }
                self.host("performMemoryStore", &[effect.clone(), store, signal, logger])
            }
            Some("captureModelCatalog") => self.catalog(effect),
            Some("prepareToolSources") => self.host(
                "prepareSources",
                &[
                    effect.clone(),
                    self.get("direct")?,
                    self.get("initialTools")?,
                    self.bind(|s, [v, ..]| {
                        s.put("tools", &v)?;
                        Ok(s.js.undefined())
                    })?,
                    self.bind(|s, _| s.js.opt_get_static(&s.call("callbacks", &[])?, "logger"))?,
                    self.get("failed")?,
                ],
            ),
            Some("executeTool" | "execute") => self.execute(effect),
            Some("settleTools") => j.call_static(&self.batch()?, "settle", std::slice::from_ref(effect)),
            Some("continueAround") => self.continue_around(effect),
            _ => j.call_static(&self.get("capabilities")?, "perform", &[effect.clone(), context]),
        }
    }
    fn continue_around(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.get("around")?) {
            return Err(j.error("Error", "Missing around-tool capability"));
        }
        let result = j.call_static(
            &self.field("around", "port")?,
            "perform",
            &[j.get_static(effect, "actions")?],
        )?;
        self.child(&[("effect", effect.clone())])?
            .resume(result, Self::around_received)
    }
    fn around_received(&self, [rows, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        for row in j.elements(&rows)? {
            let slot = j.get_static(&row, "slot")?;
            if j.equal(
                &j.get_static(&j.get_static(&row, "receipt")?, "kind")?,
                &j.string("pipelineExpired"),
            ) {
                self.expire(slot)?;
            }
        }
        j.record_static(&[
            ("kind", j.string("aroundReceived")),
            ("id", self.field("effect", "id")?),
            ("receipts", rows),
        ])
    }
}
