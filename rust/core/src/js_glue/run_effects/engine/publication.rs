//! Publish in order. In particular a model EOF outranks a sequence drain,
//! and interrupted model metadata is ready before taking the observation lease.
use super::{Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::{
    js_glue::{iterable, session::flow::failure},
    run_engine::host_plan::receipt_scope,
};
impl<J: Js> Run<J> {
    pub(super) fn next_publication(&self) -> JsResult<J> {
        let j = self.js;
        let [packet, effects] = j.read_slots(&self.state, ["publication", "effects"])?;
        let get = |key| j.get_static(&packet, key);
        member(j, &effects, "retireToolTimers")?(&[get("retireToolTimers")?])?;
        if !j.is_undefined(&get("modelToolSlots")?) {
            member(j, &effects, "projectProgramTools")?(&[get("modelToolSlots")?])?;
        }
        if !j.is_undefined(&get("rootCorrelation")?) {
            member(j, &effects, "bindRunLogger")?(&[get("rootCorrelation")?])?;
        }
        if !j.is_undefined(&get("hookFailures")?) {
            member(j, &effects, "warnHooks")?(&[get("hookFailures")?])?;
        }
        if !j.is_undefined(&get("admissionFailure")?) {
            let [message, code, report] = j.read_slots(&get("admissionFailure")?, ["message", "code", "report"])?;
            let retained = j.get_static(&get("admissionFailure")?, "error")?;
            if !j.is_undefined(&retained) {
                let errors = j.get_static(&effects, "errors")?;
                let reason = j.call_static(&j.global_value("Reflect")?, "get", &[errors, retained])?;
                return Err(j.throw(failure::reported(j, &self.get("host")?, reason, report)?));
            }
            if j.truthy(&j.get_static(&get("admissionFailure")?, "aborted")?) {
                let reason = j.get_static(&j.get_static(&effects, "signal")?, "reason")?;
                return Err(j.throw(failure::reported(j, &self.get("host")?, reason, report)?));
            }
            let object = j.get_static(&j.global()?, "Object")?;
            let assign = member(j, &object, "assign")?;
            let (error, details) = if j.equal(&code, &j.string("LIFECYCLE_HOOK_STOP")) {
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
            return Err(j.throw(assign(&[error, details])?));
        }
        if !j.is_undefined(&get("forgetSpans")?) {
            iterable::for_each(j, &get("forgetSpans")?, |handle| Self::forget_span(j, &effects, handle))?;
        }
        if !j.is_undefined(&get("observations")?) {
            return self.host("deliverObservation", &[get("observations")?, effects]);
        }
        if !j.is_undefined(&get("estimateUsage")?) {
            return self.host("deliverEstimate", &[get("estimateUsage")?, effects]);
        }
        if !j.is_undefined(&get("providerScope")?) {
            member(j, &effects, "beginObservationScope")?(&[get("providerScope")?])?;
        }
        self.host("resumePublication", &[effects, packet, classifier(j)?])
    }
    fn forget_span(j: J, effects: &J::Value, handle: J::Value) -> JsResult<J, ()> {
        let observer = j.get_static(effects, "observer")?;
        if !j.nullish(&observer) {
            j.call_static(&observer, "forgetSpan", &[handle])?;
        }
        Ok(())
    }
}

// Completion discriminants are internal ASCII enum names. Read the whole
// batch in one call, without walking JS arrays or retaining any reply.
fn classify(tags: &str) -> &'static str {
    let mut scope = "retain";
    for tag in tags.split(',') {
        scope = receipt_scope([
            false,
            scope == "sequence",
            tag == "modelClosed",
            tag == "model:true",
            tag == "maintenanceComplete",
            tag == "failure",
        ]);
        if scope == "model" {
            break;
        }
    }
    scope
}

pub(super) fn classifier<J: Js>(j: J) -> JsResult<J> {
    j.entry("publicationScope", |j, [tags, ..]| {
        let tags = j
            .text(&tags)
            .ok_or_else(|| j.error("TypeError", "Invalid completion tags"))?;
        Ok(j.string(classify(&tags)))
    })
}

#[cfg(test)]
mod tests {
    use super::classify;

    #[test]
    fn whole_batch_preserves_lease_priority() {
        assert_eq!(classify(""), "retain");
        assert_eq!(classify("toolStarted,model:false"), "retain");
        assert_eq!(classify("failure,model:false"), "sequence");
        assert_eq!(classify("maintenanceComplete,model:true,failure"), "model");
        assert_eq!(classify("modelClosed,maintenanceComplete"), "model");
    }
}
