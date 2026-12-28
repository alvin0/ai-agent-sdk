//! The callbacks around a tool body, and the clock of the body.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    /// The call ends with its outermost callback. The body below it starts when a callback asks for it.
    pub(super) fn start_around(&self, signal: J::Value) -> JsResult<J> {
        let j = self.js;
        let work = self.child(&[("execution", signal), ("bodies", j.new_instance("Set", &[])?)])?;
        let host = self.field("leases", "executionHost")?;
        let root = self.host(
            "runAround",
            &[
                self.get("around")?,
                self.get("toolContext")?,
                self.policies()?,
                self.get("errors")?,
                self.get("fault")?,
                work.bind(Self::around_body)?,
                self.field("effect", "deadline")?,
                host,
            ],
        )?;
        self.lease("track", &[root, self.get("tracking")?])
    }
    fn around_body(&self, _: Args<J>) -> JsResult<J> {
        self.measured(&self.get("slot")?, &self.get("tool")?, |run, _| {
            run.launch_body(
                (run.get("execution")?, run.get("bodies")?),
                run.body_fields(&run.get("effect")?)?,
                (&run.get("tool")?, &run.get("slot")?),
            )
        })
    }
    pub(super) fn launch_body(
        &self,
        (signal, tracking): (J::Value, J::Value),
        [turn, step, deadline]: [J::Value; 3],
        (tool, slot): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        if self.js.is_undefined(&deadline) {
            self.lease("launchTool", &[tool.clone(), turn, step, signal, tracking])
        } else {
            self.lease(
                "launchTimedTool",
                &[slot.clone(), tool.clone(), turn, step, deadline, signal, tracking],
            )
        }
    }
    pub(super) fn measured(&self, slot: &J::Value, tool: &J::Value, launch: super::Method<J>) -> JsResult<J> {
        let j = self.js;
        let work = self.get("work")?;
        if j.is_undefined(&work) {
            return launch(self, std::array::from_fn(|_| j.undefined()));
        }
        let person = j.truthy(&j.get_static(&j.get_static(tool, "tool")?, "awaitsPerson")?);
        j.call_static(
            &work,
            "measure",
            &[
                slot.clone(),
                j.string(if person { "person" } else { "tool" }),
                self.bind(launch)?,
            ],
        )
    }
    pub(super) fn timer(&self, slot: &J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.field("leases", "timers")?, "get", std::slice::from_ref(slot))
    }
}
