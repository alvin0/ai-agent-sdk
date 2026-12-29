//! Ownership of policy waves, around continuations and lazy tool batches.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn entered(&self, _: Args<J>) -> JsResult<J> {
        self.put("hasEntered", &self.js.boolean(true))?;
        Ok(self.js.undefined())
    }
    pub(super) fn failed(&self, [id, cause, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let host = self.field("leases", "executionHost")?;
        let failure = crate::js_glue::tool_flow::ending(j, [self.get("errors")?, cause, host])?;
        j.extend(&failure, &[("kind", j.string("failure")), ("id", id)])?;
        Ok(failure)
    }
    pub(super) fn checkpoint(&self, [id, snapshot, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&self.field("leases", "programs")?) {
            j.set_static(&self.lease("capability", &[id])?, "checkpoint", &snapshot)?;
        }
        Ok(j.undefined())
    }
    pub(super) fn close_ports(&self, _: Args<J>) -> JsResult<J> {
        self.host("releaseRun", std::slice::from_ref(&self.state))
    }
    pub(super) fn close_reason(&self, _: Args<J>) -> JsResult<J> {
        let reason = self.field("signal", "reason")?;
        if self.js.nullish(&reason) {
            self.js.call_static(&self.get("errors")?, "at", &[self.js.number(-1.0)])
        } else {
            Ok(reason)
        }
    }
    pub(super) fn index(&self, obj: &J::Value, key: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.js.global_value("Reflect")?, "get", &[obj.clone(), key])
    }
}
