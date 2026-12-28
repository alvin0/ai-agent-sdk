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

    pub(super) fn start_tool(&self, effect: &J::Value, context: J::Value) -> JsResult<J> {
        let j = self.js;
        let get = |k| j.get_static(effect, k);
        let entry = self.lease("capability", &[get("args")?])?;
        let [tool, slot, checkpoint] = j.read_slots(&entry, ["tool", "slot", "checkpoint"])?;
        let started = self.field("leases", "started")?;
        if !j.equal(&slot, &get("slot")?) || j.truthy(&j.call_static(&started, "has", std::slice::from_ref(&slot))?) {
            return Err(j.error("Error", "Invalid tool capability"));
        }
        if !j.is_undefined(&get("retain")?) {
            j.set_static(&entry, "retain", &j.boolean(true))?;
        }
        if j.truthy(&get("retain")?) {
            j.set_static(
                &entry,
                "startedAt",
                &j.call_static(&j.global_value("performance")?, "now", &[])?,
            )?;
        }
        let action = get("action")?;
        // Launch serializes exactly Finish or CallUser with zero or one
        // attachment. Do not allocate two bound JS methods per tool.
        let result = if j.equal(&j.get_static(&action, "op")?, &j.string("finish")) {
            j.get_static(&action, "value")?
        } else {
            let [key, _, args] = j.read_slots(&action, ["key", "op", "args"])?;
            self.attach_program(&args, (effect, &tool), (checkpoint, context.clone()))?;
            let around = j.equal(&key, &j.string("around"));
            self.start_launch(effect, (&entry, &slot), (tool, around))?
        };
        let result = self.joined(&slot, result)?;
        j.call_static(&started, "set", &[slot, result])?;
        if j.is_undefined(&get("settle")?) || j.truthy(&self.field("runSignal", "aborted")?) {
            return j.record_static(&[("kind", j.string("toolStarted")), ("id", get("id")?)]);
        }
        // A plain body starts with its announcement. A synchronous result must
        // still let the reader cancel at tool-call before the batch commits.
        let slots = get("settle")?;
        if !j.is_undefined(&j.opt_get_static(&context, "heard")?) {
            return self.settle(effect, slots);
        }
        let listen = self.direct("listen")?;
        if j.is_undefined(&listen) {
            return self.settle(effect, slots);
        }
        let heard = j.invoke(&listen, &j.undefined(), &[])?;
        self.child(&[("launched", effect.clone()), ("settlements", slots)])?
            .resume(heard, |run, _| {
                run.settle(&run.get("launched")?, run.get("settlements")?)
            })
    }
    fn attach_program(
        &self,
        args: &J::Value,
        (effect, tool): (&J::Value, &J::Value),
        (checkpoint, context): (J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let j = self.js;
        if j.numeric(&j.get_static(args, "length")?) != Some(1.0) {
            return Ok(());
        }
        let program = j.get_static(args, "0")?;
        if !j.truthy(&program) {
            return Ok(());
        }
        let snapshot = if j.nullish(&checkpoint) {
            j.opt_get_static(&context, "snapshot")?
        } else {
            checkpoint
        };
        self.connect(effect, program, (tool, snapshot))
    }
    fn start_launch(
        &self,
        effect: &J::Value,
        (entry, slot): (&J::Value, &J::Value),
        (tool, around): (J::Value, bool),
    ) -> JsResult<J> {
        let j = self.js;
        if !j.truthy(&j.get_object_static(entry, "retain")?) {
            self.lease("forget", std::slice::from_ref(slot))?;
        }
        let timers = self.get("timers")?;
        let timed = j.truthy(&j.call_static(&timers, "has", std::slice::from_ref(slot))?);
        let tracking = if timed {
            j.new_instance("Set", &[])?
        } else {
            self.field("leases", "inFlightTools")?
        };
        // Keep a JS child alive only when a clock or a timer may resume it.
        if !timed && !around && j.is_undefined(&self.get("work")?) {
            let signal = self.lease("toolSignal", &[])?;
            let fields = self.body_fields(effect)?;
            return self.launch_body((signal, tracking), fields, (&tool, slot));
        }
        let op = self.child(&[
            ("tool", tool.clone()),
            ("slot", slot.clone()),
            ("effect", effect.clone()),
            ("tracking", tracking),
            ("around", j.get_static(effect, "around")?),
            ("toolContext", j.get_static(entry, "context")?),
        ])?;
        if around {
            // Only the body inside its callbacks is work.
            return op.pipeline(std::array::from_fn(|_| j.undefined()));
        }
        op.measured(slot, &tool, Self::pipeline)
    }
    fn pipeline(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        let timer = self.timer(&self.get("slot")?)?;
        if j.is_undefined(&timer) {
            return self.body(self.lease("toolSignal", &[])?);
        }
        let pending = j.call_static(&timer, "read", &[self.bind(|s, [signal, ..]| s.body(signal))?])?;
        if !j.is_instance(&pending, &j.global_value("Promise")?)? {
            return self.completed(&pending);
        }
        let task = j.call_static(
            &pending,
            "then",
            &[self.bind(|s, [reply, ..]| s.completed(&reply))?, self.get("fault")?],
        )?;
        self.lease("track", &[task])
    }
    fn body(&self, signal: J::Value) -> JsResult<J> {
        if !self.js.is_undefined(&self.get("around")?) {
            return self.start_around(signal);
        }
        let fields = self.body_fields(&self.get("effect")?)?;
        self.launch_body(
            (signal, self.get("tracking")?),
            fields,
            (&self.get("tool")?, &self.get("slot")?),
        )
    }
    pub(super) fn body_fields(&self, effect: &J::Value) -> JsResult<J, [J::Value; 3]> {
        let j = self.js;
        let [first, turn, step] = j.read_slots(effect, ["deadline", "turn", "step"])?;
        let deadline = if j.is_undefined(&first) {
            first
        } else {
            j.get_object_static(effect, "deadline")?
        };
        Ok([turn, step, deadline])
    }
    fn completed(&self, reply: &J::Value) -> JsResult<J> {
        let j = self.js;
        if j.equal(&j.get_static(reply, "kind")?, &j.string("settled")) {
            return j.get_static(reply, "value");
        }
        self.timed_out(&self.get("slot")?)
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
