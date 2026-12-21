//! Finish a session hook wave on the same stack unless admission suspends.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::member;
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
        let call = member(j, &end, "call")?;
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
        let packet = call(&[engine, stringify(input)?])?;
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
        let call = member(j, &finish, "call")?;
        let stringify = self.live_method("JSON", "stringify")?;
        let input = j.record_static(&[("id", self.field("effect", "id")?), ("reply", reply)])?;
        let packet = call(&[self.get("engine")?, stringify(input)?])?;
        let [publish, conversation] = j.read_slots(&self.state, ["publish", "conversationId"])?;
        if j.is_undefined(&publish) {
            return Ok(j.undefined());
        }
        iterable::for_each(j, &self.live_method("JSON", "parse")?(packet)?, |message| {
            let event = j.record_static(&[
                ("type", j.string("hook-system-message")),
                ("hookEventName", j.string("SessionEnd")),
                ("message", message),
            ])?;
            if !j.is_undefined(&conversation) {
                j.set_static(&event, "conversationId", &conversation)?;
            }
            j.invoke(&publish, &j.undefined(), &[event])?;
            Ok(())
        })?;
        Ok(j.undefined())
    }
}
