//! Program attachments borrow the current tool slot and its checkpoint.
//! The parent deadline pauses and resumes with human-input waits.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::promise::promise;
impl<J: Js> Run<J> {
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
    pub(super) fn connect(
        &self,
        effect: &J::Value,
        attachment: J::Value,
        (tool, snapshot): (&J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let j = self.js;
        let slot = j.get_static(effect, "slot")?;
        let programs = self.field("leases", "programs")?;
        if j.is_undefined(&self.direct("programHost")?) || j.is_undefined(&programs) {
            return Err(j.error("Error", "Missing program capability"));
        }
        let host = self.direct("programHost")?;
        let call = j.get_static(tool, "call")?;
        let lifecycle = self.direct("lifecycle")?;
        let tools = self.get("tools")?;
        let position = self.host("copy", &[self.get("logContext")?])?;
        for k in ["turn", "step"] {
            j.extend(&position, &[(k, j.get_static(effect, k)?)])?;
        }
        let child = self.child(&[
            ("slot", slot.clone()),
            ("tool", tool.clone()),
            ("snapshot", snapshot),
            ("programs", programs.clone()),
        ])?;
        let input = j.record_static(&[
            ("lifecycle", lifecycle),
            ("notifyResult", self.get("resultWave")?),
            ("tools", tools),
            ("position", position),
            ("signal", self.lease("toolSignal", &[])?),
            ("teardownMs", self.teardown()?),
            ("policies", self.policies()?),
            ("broker", self.direct("approvals")?),
            ("errors", self.get("errors")?),
            ("retained", j.get_static(&programs, "retained")?),
            ("wait", bind_pair!(child, program_wait)?),
            ("publication", self.publication()?),
            ("checkpoint", bind_pair!(child, program_checkpoint)?),
            ("ask", bind_pair!(child, program_ask)?),
        ])?;
        let state = self.host("programState", &[host, call])?;
        let close = crate::js_glue::tool_flow::attach(j, [state, attachment, input])?;
        j.call_static(&j.get_static(&programs, "closes")?, "set", &[slot, close])?;
        Ok(())
    }
    /// The slot ends after the nested call that its program left.
    pub(super) fn joined(&self, slot: &J::Value, task: J::Value) -> JsResult<J> {
        let j = self.js;
        let programs = self.field("leases", "programs")?;
        if j.is_undefined(&programs)
            || !j.is_instance(&task, &j.global_value("Promise")?)?
            || !j.truthy(&j.call_static(&j.get_static(&programs, "closes")?, "has", std::slice::from_ref(slot))?)
        {
            return Ok(task);
        }
        self.child(&[("slot", slot.clone())])?.resume(task, Self::left)
    }
    fn left(&self, [outcome, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if crate::js_glue::tool_flow::fatal(j, &outcome)? {
            return Ok(outcome);
        }
        let calling = self.call("closeProgram", &[self.get("slot")?])?;
        if j.is_undefined(&calling) {
            return Ok(outcome);
        }
        let settled = self.host("settlesWithin", &[calling, self.teardown()?])?;
        self.child(&[("outcome", outcome)])?.resume(settled, Self::abandoned)
    }
    fn abandoned(&self, [settled, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&settled) {
            return self.get("outcome");
        }
        let name = j.call_static(&self.field("leases", "names")?, "get", &[self.get("slot")?])?;
        let stage = j.string("nested call");
        let error = self.host("stageTeardown", &[self.teardown()?, name, stage, j.undefined()])?;
        j.write_slot(&self.get("marks")?, "abandoned", &error)?;
        j.call_static(&self.field("leases", "executionHost")?, "fault", &[error])
    }
    fn publication(&self) -> JsResult<J> {
        let j = self.js;
        let observer = self.get("observer")?;
        if j.is_undefined(&observer) && !j.equal(&self.direct("publishEvents")?, &j.boolean(true)) {
            return Ok(j.undefined());
        }
        j.record_static(&[
            ("stamp", self.field("host", "runStamp")?),
            ("observation", observer),
            ("notifyStream", self.direct("notifyProgramStream")?),
        ])
    }
    /// The broker of the run answers the questions of a program too.
    fn program_ask(&self, [question, signal, ..]: Args<J>) -> JsResult<J> {
        let broker = self.direct("userInput")?;
        let [request, timeout] = self.js.read_slots(&question, ["request", "timeoutMs"])?;
        self.host("runUserInputEffect", &[broker, request, timeout, signal])
    }
    fn program_wait(&self, [waiting, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let slot = self.get("slot")?;
        if !j.truthy(&j.call_static(&self.field("programs", "closes")?, "has", std::slice::from_ref(&slot))?) {
            return Ok(j.undefined());
        }
        let timer = j.call_static(&self.get("timers")?, "get", std::slice::from_ref(&slot))?;
        if !j.nullish(&timer) {
            j.call_static(&timer, "wait", std::slice::from_ref(&waiting))?;
        }
        let deadline = j.call_static(
            &self.field("programs", "deadlines")?,
            "get",
            std::slice::from_ref(&slot),
        )?;
        if !j.nullish(&deadline) {
            j.invoke(&deadline, &j.undefined(), std::slice::from_ref(&waiting))?;
        }
        if !j.truthy(&j.get_static(&self.field("tool", "tool")?, "awaitsPerson")?) && !j.nullish(&self.get("work")?) {
            let label = if j.truthy(&waiting) { "person" } else { "tool" };
            j.call_static(&self.get("work")?, "change", &[slot, j.string(label)])?;
        }
        Ok(j.undefined())
    }
    fn program_checkpoint(&self, [call, signal, ..]: Args<J>) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        promise(js, move |scope| async move {
            let run = Self::new(js, state);
            let message = run.field("host", "messageOf")?;
            let Some(pending) = run.begin_checkpoint(call, signal)? else {
                return Ok(js.undefined());
            };
            let result = match pending {
                Ok(pending) => scope.wait_result(Ok(pending)).await,
                Err(error) => Err(error),
            };
            match result {
                Ok(_) => Ok(js.undefined()),
                Err(error) => js.invoke(&message, &js.undefined(), &[js.caught(error)?]),
            }
        })
    }
    fn begin_checkpoint(self, call: J::Value, signal: J::Value) -> JsResult<J, Option<JsResult<J>>> {
        let js = self.js;
        let callback = js.opt_get_static(&self.direct("hooks")?, "checkpoint")?;
        let snapshot = self.get("snapshot")?;
        if js.is_undefined(&callback) || js.is_undefined(&snapshot) {
            return Ok(None);
        }
        Ok(Some(self.submit_checkpoint(&callback, (call, signal, snapshot))))
    }
    fn submit_checkpoint(
        &self,
        callback: &J::Value,
        (call, signal, snapshot): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        // int32y run-engine-effects.ts:118, before evaluating the frozen event.
        let method = js.get_static(callback, "call")?;
        let receiver = self.direct("hooks")?;
        let event = js.record_static(&[
            ("kind", js.string("before-tool-dispatch")),
            ("call", self.host("deepFreeze", &[call])?),
            ("snapshot", self.host("deepFreeze", &[snapshot])?),
            ("parentCallId", js.get_static(&self.field("tool", "call")?, "callId")?),
            ("signal", signal),
        ])?;
        js.invoke(&method, callback, &[receiver, event])
            .or_else(|e| js.member_failure(&method, "callback.call", e))
    }
}
