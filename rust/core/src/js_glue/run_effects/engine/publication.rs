//! Publish in order. In particular a model EOF outranks a sequence drain,
//! and interrupted model metadata is ready before taking the observation lease.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::{js_glue::iterable, run_engine::host_plan::receipt_scope};
impl<J: Js> Run<J> {
    pub(super) fn next_publication(&self) -> JsResult<J> {
        let j = self.js;
        let [packet, effects] = j.read_slots(&self.state, ["publication", "effects"])?;
        let get = |key| j.get_static(&packet, key);
        member(j, &effects, "retireToolTimers")?(&[get("retireToolTimers")?])?;
        if !j.is_undefined(&get("modelToolSlots")?) {
            member(j, &effects, "projectProgramTools")?(&[get("modelToolSlots")?])?;
        }
        member(j, &effects, "publishDetached")?(&[get("detachedAround")?])?;
        if !j.is_undefined(&get("admissionFailure")?) {
            let [message, code, report] = j.read_slots(&get("admissionFailure")?, ["message", "code", "report"])?;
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
        if !j.is_undefined(&get("rootCorrelation")?) {
            member(j, &effects, "bindRunLogger")?(&[get("rootCorrelation")?])?;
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
        let resume = j.get_static(&effects, "resume")?;
        let work = j.get_static(&get("step")?, "effects")?;
        j.invoke(&resume, &effects, &[work, bind_pair!(self, publication_reply)?, packet])
    }
    fn forget_span(j: J, effects: &J::Value, handle: J::Value) -> JsResult<J, ()> {
        let observer = j.get_static(effects, "observer")?;
        if !j.nullish(&observer) {
            j.call_static(&observer, "forgetSpan", &[handle])?;
        }
        Ok(())
    }
    fn next_scope(j: J, scope: &'static str, reply: &J::Value) -> JsResult<J, &'static str> {
        if scope == "model" {
            return Ok(scope);
        }
        let kind = |name| -> JsResult<J, bool> { Ok(j.equal(&j.get_static(reply, "kind")?, &j.string(name))) };
        let closed = kind("modelClosed")?;
        let eof = !closed && kind("model")? && j.truthy(&j.get_static(reply, "eof")?);
        let drain = scope == "sequence";
        let maintenance = !closed && !eof && !drain && kind("maintenanceComplete")?;
        let failed = !closed && !eof && !drain && !maintenance && kind("failure")?;
        Ok(receipt_scope([false, drain, closed, eof, maintenance, failed]))
    }
    fn publication_reply(&self, [replies, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let effects = self.get("effects")?;
        let stamp = j.call_static(&effects, "stamp", &[])?;
        if j.is_undefined(&replies) {
            let metadata = j.call_static(&effects, "interruptedModel", std::slice::from_ref(&stamp))?;
            self.put("stamp", &stamp)?;
            return self.resume(metadata, Self::publication_abort);
        }
        let mut scope = "retain";
        iterable::for_each(j, &replies, |reply| {
            scope = Self::next_scope(j, scope, &reply)?;
            Ok(())
        })?;
        let input = j.record_static(&[
            ("replies", replies),
            ("stamp", stamp),
            ("background", j.call_static(&effects, "takeBackground", &[])?),
        ])?;
        if scope != "retain" {
            j.set_static(
                &input,
                "providerSequence",
                &j.call_static(&effects, "takeObservationReceipt", &[])?,
            )?;
        }
        if scope == "model" {
            for key in ["modelReport", "modelTiming", "accountingStop"] {
                j.set_static(&input, key, &j.get_static(&effects, key)?)?;
            }
        }
        j.record_static(&[("kind", j.string("resume")), ("input", input)])
    }
    fn publication_abort(&self, [metadata, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let effects = self.get("effects")?;
        let input = j.record_static(&[("stamp", self.get("stamp")?)])?;
        j.spread(&input, metadata)?;
        j.set_static(
            &input,
            "providerSequence",
            &j.call_static(&effects, "takeObservationReceipt", &[])?,
        )?;
        let mark = j.get_static(&effects, "markModelDispatchAbort")?;
        let work = j.get_static(&self.field("publication", "step")?, "effects")?;
        if j.truthy(&j.invoke(&mark, &effects, &[work])?) {
            j.set_static(&input, "beforeModelDispatch", &j.boolean(true))?;
        }
        j.record_static(&[("kind", j.string("abort")), ("input", input)])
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
