//! Publish in order. In particular a model EOF outranks a sequence drain,
//! and interrupted model metadata is ready before taking the observation lease.
use super::{Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::{
    js_glue::{iterable, session::flow::failure},
    run_engine::host_plan::publication::{Delivery, Prelude, Refusal, classify, delivery, prepare},
};
impl<J: Js> Run<J> {
    pub(super) fn next_publication(&self) -> JsResult<J> {
        let j = self.js;
        let [packet, effects] = j.read_slots(&self.state, ["publication", "effects"])?;
        let get = |key| j.get_static(&packet, key);
        let present = |field| get(field).map(|value| !j.is_undefined(&value));
        prepare(|action| -> JsResult<J, ()> {
            match action {
                Prelude::Retire => {
                    member(j, &effects, "retireToolTimers")?(&[get("retireToolTimers")?])?;
                }
                Prelude::Catalog if present("modelToolSlots")? => {
                    member(j, &effects, "projectProgramTools")?(&[get("modelToolSlots")?])?;
                }
                Prelude::Correlate if present("rootCorrelation")? => {
                    member(j, &effects, "bindRunLogger")?(&[get("rootCorrelation")?])?;
                }
                Prelude::Warn if present("hookFailures")? => {
                    member(j, &effects, "warnHooks")?(&[get("hookFailures")?])?;
                }
                Prelude::Admit if present("admissionFailure")? => self.refused(&packet, &effects)?,
                Prelude::Forget if present("forgetSpans")? => {
                    iterable::for_each(j, &get("forgetSpans")?, |handle| Self::forget_span(j, &effects, handle))?;
                }
                _ => {}
            }
            Ok(())
        })?;
        match delivery(present("observations")?, || present("estimateUsage"))? {
            Delivery::Observe => return self.host("deliverObservation", &[get("observations")?, effects]),
            Delivery::Estimate => return self.host("deliverEstimate", &[get("estimateUsage")?, effects]),
            Delivery::Proceed => {}
        }
        if present("providerScope")? {
            member(j, &effects, "beginObservationScope")?(&[get("providerScope")?])?;
        }
        self.host("resumePublication", &[effects, packet, classifier(j)?])
    }
    fn refused(&self, packet: &J::Value, effects: &J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let get = |key| j.get_static(packet, key);
        let [message, code, report] = j.read_slots(&get("admissionFailure")?, ["message", "code", "report"])?;
        let retained = j.get_static(&get("admissionFailure")?, "error")?;
        let kind = Refusal::classify(
            !j.is_undefined(&retained),
            || j.get_static(&get("admissionFailure")?, "aborted").map(|v| j.truthy(&v)),
            j.text(&code).as_deref(),
        )?;
        if kind == Refusal::Retained {
            let errors = j.get_static(effects, "errors")?;
            let reason = j.call_static(&j.global_value("Reflect")?, "get", &[errors, retained])?;
            return Err(j.throw(failure::reported(j, &self.get("host")?, reason, report)?));
        }
        if kind == Refusal::Aborted {
            let reason = j.get_static(&j.get_static(effects, "signal")?, "reason")?;
            return Err(j.throw(failure::reported(j, &self.get("host")?, reason, report)?));
        }
        let object = j.get_static(&j.global()?, "Object")?;
        let assign = member(j, &object, "assign")?;
        let (error, details) = if kind == Refusal::Stopped {
            (
                j.construct(&self.field("host", "LifecycleHookStop")?, &[message])?,
                j.record_static(&[("report", report)])?,
            )
        } else {
            (
                j.new_instance("Error", &[message])?,
                j.record_static(&[("code", code), ("report", report)])?,
            )
        };
        Err(j.throw(assign(&[error, details])?))
    }
    fn forget_span(j: J, effects: &J::Value, handle: J::Value) -> JsResult<J, ()> {
        let observer = j.get_static(effects, "observer")?;
        if !j.nullish(&observer) {
            j.call_static(&observer, "forgetSpan", &[handle])?;
        }
        Ok(())
    }
}

pub(super) fn classifier<J: Js>(j: J) -> JsResult<J> {
    j.entry("publicationScope", |j, [tags, ..]| {
        let tags = j
            .text(&tags)
            .ok_or_else(|| j.error("TypeError", "Invalid completion tags"))?;
        Ok(j.string(classify(&tags)))
    })
}
