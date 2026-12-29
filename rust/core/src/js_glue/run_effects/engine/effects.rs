//! An issued batch can complete on the caller's stack. Only a hook timer
//! always schedules a reaction. An issued commit keeps its receipt on abort.
use super::super::{TEARDOWN_MS, hooks, resolver};
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn interrupt_model(&self, [stamp, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let timeout = self.option("modelTeardownMs", j.number(TEARDOWN_MS))?;
        self.interrupt([stamp, timeout, j.undefined(), j.undefined()])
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
    pub(super) fn linger_execution(&self, [effect, ..]: Args<J>) -> JsResult<J> {
        self.linger_for(super::linger::EXECUTION, effect, &self.js.array(&[])?)
    }
    pub(super) fn perform(&self, [effect, context, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let effect = &effect;
        let get = |k| j.get_static(effect, k);
        let kind = j.text(&get("kind")?);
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
            Some("toolPolicyAbort") => Err(j.throw(j.call_static(
                &self.field("host", "ToolError")?,
                "fatal",
                &[get("message")?, get("code")?],
            )?)),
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
            _ => j.call_static(&self.get("capabilities")?, "perform", &[effect.clone(), context]),
        }
    }
}
