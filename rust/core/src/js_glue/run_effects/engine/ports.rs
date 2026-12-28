//! Ownership of policy waves, around continuations and lazy tool batches.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn setup_ports(&self, plan: &super::EffectProfile) -> JsResult<J, ()> {
        let j = self.js;
        self.bind_methods()?;
        if plan.measure {
            self.put("work", &self.host("runWorkClock", &[])?)?;
        }
        if plan.observe {
            self.put(
                "observer",
                &self.host("runObservationEffects", &[self.direct("observation")?])?,
            )?;
        }
        // Stop read-ahead at an unfamiliar discriminant so the engine can reject it first.
        let batch = j.number(f64::from(plan.batch));
        let batch = if plan.batch > 1 {
            // Completed blocks remain live through the following read.
            let ahead = if plan.progress.is_some() {
                "block-end usage finish"
            } else {
                concat!(
                    "block-start text-delta reasoning-delta image-delta tool-call-delta ",
                    "block-end usage usage-progress finish"
                )
            };
            // A read grant stops before the next item if its block index is outside the permitted range.
            j.record_static(&[("size", batch), ("ahead", j.string(ahead)), ("index", j.number(0.))])?
        } else {
            batch
        };
        self.host(
            "openRun",
            &[
                self.state.clone(),
                j.boolean(plan.own_context),
                batch,
                super::progress(j, plan),
            ],
        )?;
        if plan.bind_logger {
            self.setup_logger()?;
        }
        let issue = j.entry("run.issue", |js, [state, _, _]| Run::new(js, state).issue_capability())?;
        self.host("openTools", &[self.state.clone(), j.boolean(plan.programs), issue])?;
        Ok(())
    }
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
