//! Tool body launch and settlement.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    // Execution may return on the caller's stack. Start it now but leave
    // the result out of the journal until the reader hears its call.
    pub(super) fn after_announcement(&self, effects: &J::Value, context: &J::Value, apply: J::Value) -> JsResult<J> {
        let j = self.js;
        if !j.equal(&j.get_static(context, "notification")?, &j.string("hold")) {
            return Ok(apply);
        }
        let first = j.get_static(effects, "0")?;
        if !j.equal(&j.opt_get_static(&first, "kind")?, &j.string("executeTool")) {
            return Ok(apply);
        }
        let heard = j.invoke(&self.direct("listen")?, &j.undefined(), &[])?;
        self.child(&[("heard", heard), ("apply", apply)])?
            .bind(|run, [answers, ..]| {
                run.put("answers", &answers)?;
                run.resume(run.get("heard")?, Self::commit_announced)
            })
    }

    fn commit_announced(&self, _: Args<J>) -> JsResult<J> {
        // The consumer can still cancel a synchronous result in its first reaction.
        let answers = if self.js.truthy(&self.field("runSignal", "aborted")?) {
            self.js.null()
        } else {
            self.get("answers")?
        };
        self.call("apply", &[answers])
    }

    pub(super) fn settle_group(&self, [effect, slots, ..]: Args<J>) -> JsResult<J> {
        self.settle(&effect, slots)
    }
    pub(super) fn join_program(&self, [slot, task, ..]: Args<J>) -> JsResult<J> {
        self.joined(&slot, task)
    }
    pub(super) fn attach_program(&self, [effect, program, entry, context]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let [tool, checkpoint] = j.read_slots(&entry, ["tool", "checkpoint"])?;
        let snapshot = if j.nullish(&checkpoint) {
            j.opt_get_static(&context, "snapshot")?
        } else {
            checkpoint
        };
        self.connect(&effect, program, (&tool, snapshot))?;
        Ok(j.undefined())
    }
    pub(super) fn timed_launch(&self, [slot, timer, launch, track]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let pending = j.call_static(&timer, "read", &[launch])?;
        let state = self.child(&[("slot", slot)])?;
        if !j.is_instance(&pending, &j.global_value("Promise")?)? {
            return state.completed(&pending);
        }
        let done = state.bind(|s, [reply, ..]| s.completed(&reply))?;
        let task = j.call_static(&pending, "then", &[done, self.get("fault")?])?;
        j.invoke(&track, &j.undefined(), &[task])
    }
    fn completed(&self, reply: &J::Value) -> JsResult<J> {
        let j = self.js;
        if j.equal(&j.get_static(reply, "kind")?, &j.string("settled")) {
            return j.get_static(reply, "value");
        }
        self.timed_out(&self.get("slot")?)
    }
    pub(super) fn timer(&self, slot: &J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.get("timers")?, "get", std::slice::from_ref(slot))
    }
    /// A capability that the review needs stays.
    pub(super) fn timed_out(&self, slot: &J::Value) -> JsResult<J> {
        self.lease("retireTimer", std::slice::from_ref(slot))?;
        self.js.record_static(&[("kind", self.js.string("pipelineTimedOut"))])
    }
    /// Did the time limit of this call pass?
    pub(super) fn is_late(&self, slot: &J::Value) -> JsResult<J, bool> {
        let timer = self.timer(slot)?;
        Ok(!self.js.is_undefined(&timer) && self.js.truthy(&self.js.call_static(&timer, "expired", &[])?))
    }
}
