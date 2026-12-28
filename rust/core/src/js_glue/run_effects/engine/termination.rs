//! Finish a session hook wave on the same stack unless admission suspends.
use super::{Args, Js, JsResult, Run};

use crate::js_glue::iterable;
impl<J: Js> Run<J> {
    pub(super) fn end_lifecycle(&self) -> JsResult<J> {
        let j = self.js;
        let [engine, registration, reason, conversation, run] = j.read_slots(
            &self.state,
            ["engine", "registration", "reason", "conversationId", "runId"],
        )?;
        j.call_static(&registration, "close", &[])?;
        if j.numeric(&j.get_static(&j.get_static(&registration, "metadata")?, "length")?) == Some(0.0) {
            return Ok(j.undefined());
        }
        let [end, finish] = j.read_slots(&engine, ["endLifecycle", "finishLifecycle"])?;
        if j.is_undefined(&end) || j.is_undefined(&finish) {
            return Err(j.error("Error", "Missing lifecycle termination binding"));
        }
        let parse = self.live_method("JSON", "parse")?;
        // int32y run-lifecycle-admission.ts:35
        let call = j.get_static(&end, "call")?;
        let stringify = self.live_method("JSON", "stringify")?;
        let input = j.record_static(&[
            ("reason", reason),
            (
                "conversationId",
                if j.nullish(&conversation) {
                    j.string("")
                } else {
                    conversation.clone()
                },
            ),
        ])?;
        let packet = j
            .invoke(&call, &end, &[engine, stringify(input)?])
            .or_else(|e| j.member_failure(&call, "endLifecycle.call", e))?;
        let effect = parse(packet)?;
        if j.equal(&effect, &j.null()) {
            return Ok(j.undefined());
        }
        let signal = j.get_static(&j.new_instance("AbortController", &[])?, "signal")?;
        let (request, identity) = if j.is_undefined(&run) {
            (effect.clone(), j.record_static(&[("conversationId", conversation)])?)
        } else {
            (self.copy(effect.clone(), &[("runId", run)])?, j.undefined())
        };
        let produced = self.host("performLifecycleAdmission", &[registration, request, signal, identity])?;
        self.put("finish", &finish)?;
        self.put("effect", &effect)?;
        self.resume(produced, Self::publish_end)
    }
    fn publish_end(&self, [reply, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let finish = self.get("finish")?;
        // int32y run-lifecycle-admission.ts:42
        let call = j.get_static(&finish, "call")?;
        let stringify = self.live_method("JSON", "stringify")?;
        let input = j.record_static(&[("id", self.field("effect", "id")?), ("reply", reply)])?;
        let packet = j
            .invoke(&call, &finish, &[self.get("engine")?, stringify(input)?])
            .or_else(|e| j.member_failure(&call, "finishLifecycle.call", e))?;
        let [publish, conversation, run] = j.read_slots(&self.state, ["publish", "conversationId", "runId"])?;
        let effect = self.get("effect")?;
        let ids = j.record_static(&[("conversationId", conversation), ("runId", run)])?;
        if j.is_undefined(&publish) {
            return Ok(j.undefined());
        }
        iterable::for_each(j, &self.live_method("JSON", "parse")?(packet)?, |message| {
            let event = j.record_static(&[
                ("type", j.string("hook-system-message")),
                ("hookEventName", j.string("SessionEnd")),
                ("message", message),
            ])?;
            j.copy_defined(&event, &ids, &["conversationId", "runId"])?;
            j.copy_defined(&event, &effect, &["turn", "step"])?;
            j.invoke(&publish, &j.undefined(), &[event])?;
            Ok(())
        })?;
        Ok(j.undefined())
    }
}
