//! Around continuations and live per-tool clock ownership.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::tool_flow::outcome;
impl<J: Js> Run<J> {
    pub(super) fn close_around(&self) -> JsResult<J> {
        let j = self.js;
        let previous = self.take("around")?;
        if j.is_undefined(&previous) {
            return Ok(previous);
        }
        let mut reason = self.field("signal", "reason")?;
        if j.nullish(&reason) {
            reason = j.new_instance("Error", &[j.string("Tool continuation is complete")])?;
        }
        // run-effect-lifetime.ts releaseAround: close before cancelling children.
        j.call_static(
            &j.get_static(&previous, "port")?,
            "close",
            std::slice::from_ref(&reason),
        )?;
        let scope = j.get_static(&previous, "scope")?;
        j.call_labeled(
            &j.get_static(&scope, "controller")?,
            ("abort", "previous.scope.controller.abort"),
            &[reason],
        )?;
        j.call_static(&scope, "dispose", &[])?;
        crate::js_glue::iterable::for_each(j, &j.get_static(&previous, "capabilities")?, |pair| {
            let [id, cap] = j.read_slots(&pair, ["0", "1"])?;
            self.lease("forget", &[j.get_static(&cap, "slot")?, id]).map(drop)
        })?;
        let active = j.get_static(&previous, "active")?;
        if j.truthy(&j.get_static(&active, "size")?) {
            self.host(
                "settleTools",
                &[active, j.get_static(&scope, "signal")?, self.teardown()?],
            )
        } else {
            Ok(j.undefined())
        }
    }
    pub(super) fn detached(&self, [ticket, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&ticket) {
            return Ok(j.undefined());
        }
        let work = self.get("around")?;
        let direct = self.parent("direct")?;
        let take = self.direct("takeDetachedAround")?;
        let handle = if j.nullish(&take) {
            j.undefined()
        } else {
            j.invoke(&take, &direct, &[j.get_static(&ticket, "id")?])?
        };
        if j.is_undefined(&work) || j.is_undefined(&handle) {
            return Err(j.error("Error", "Missing detached tool continuation capability"));
        }
        self.put("around", &j.undefined())?;
        let caps = j.get_static(&work, "capabilities")?;
        j.call_static(
            &caps,
            "forEach",
            &[self.bind(|s, [entry, id, ..]| {
                let slot = s.js.get_static(&entry, "slot")?;
                if !s.js.truthy(&s.js.get_static(&entry, "retain")?) {
                    s.lease("forget", &[slot, id])?;
                }
                Ok(s.js.undefined())
            })?],
        )?;
        self.host("finishDetached", &[work, handle, ticket])?;
        Ok(j.undefined())
    }
    fn new_around(&self) -> JsResult<J, ()> {
        let j = self.js;
        if !j.is_undefined(&self.close_around()?) {
            return Err(j.error("Error", "An around-tool wave is still executing"));
        }
        let signal = self.get("signal")?;
        let controller = j.new_instance("AbortController", &[])?;
        let deadlines = j.new_instance("Map", &[])?;
        let capabilities = j.new_instance("Map", &[])?;
        let scope = j.record_static(&[("controller", controller.clone())])?;
        j.spread(&scope, self.host("runAbortScope", &[controller, signal])?)?;
        let owner = j.record_static(&[
            ("deadlines", deadlines),
            ("capabilities", capabilities),
            ("scope", scope),
            ("active", j.new_instance("Set", &[])?),
        ])?;
        let calls = self.child(&[("wave", owner.clone())])?;
        let port = self.host(
            "runToolAround",
            &[
                self.policies()?,
                j.record_static(&[
                    (
                        "context",
                        calls.bind(|s, [id, ..]| {
                            s.js.get_static(
                                &s.lease("capability", &[id, s.field("wave", "capabilities")?])?,
                                "context",
                            )
                        })?,
                    ),
                    (
                        "fault",
                        self.bind(|s, [cause, ..]| {
                            let v = s.call("fault", &[cause])?;
                            s.js.record_static(&[
                                ("error", s.js.get_static(&v, "error")?),
                                ("diagnostic", s.js.get_static(&v, "diagnostic")?),
                            ])
                        })?,
                    ),
                    ("getError", self.bind(Self::error_at)?),
                    ("execute", calls.bind(Self::execute_around)?),
                ])?,
            ],
        )?;
        j.set_static(&owner, "port", &port)?;
        self.put("around", &owner)
    }
    fn execute_around(&self, [id, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let entry = self.lease("capability", &[id, self.field("wave", "capabilities")?])?;
        let slot = j.get_static(&entry, "slot")?;
        let tool = j.get_static(&entry, "tool")?;
        let context = j.get_static(&entry, "context")?;
        let turn = j.get_static(&context, "turn")?;
        let step = j.get_static(&context, "step")?;
        let deadline = j.call_static(&self.field("wave", "deadlines")?, "get", std::slice::from_ref(&slot))?;
        let timer = self.timer(&slot)?;
        let mut signal = j.opt_get_static(&timer, "signal")?;
        if j.nullish(&signal) {
            signal = j.get_static(&self.field("wave", "scope")?, "signal")?;
        }
        let launch = self.child(&[
            ("tool", tool.clone()),
            ("turn", turn),
            ("step", step),
            ("slot", slot.clone()),
            ("execution", signal),
            ("deadline", deadline),
        ])?;
        let result = launch.measured(&slot, &tool, Self::around_launch)?;
        if j.is_instance(&result, &j.global_value("Promise")?)? {
            j.call_static(&result, "then", &[j.entry("tool-outcome", outcome)?])
        } else {
            outcome(j, [result, j.undefined(), j.undefined()])
        }
    }
    fn around_launch(&self, _: Args<J>) -> JsResult<J> {
        self.launch_body(
            (self.get("execution")?, self.field("wave", "active")?),
            [self.get("turn")?, self.get("step")?, self.get("deadline")?],
            (&self.get("tool")?, &self.get("slot")?),
        )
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
    pub(super) fn start_around(&self, effect: &J::Value, first: &J::Value) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&j.get_static(first, "fresh")?) {
            self.new_around()?;
        }
        let around = self.get("around")?;
        if j.is_undefined(&around) {
            return Err(j.error("Error", "Invalid around-tool capability"));
        }
        let slot = j.get_static(effect, "slot")?;
        let deadlines = self.field("around", "deadlines")?;
        if j.truthy(&j.call_static(&deadlines, "has", std::slice::from_ref(&slot))?) {
            return Err(j.error("Error", "Invalid around-tool capability"));
        }
        j.call_static(&deadlines, "set", &[slot.clone(), j.get_static(effect, "deadline")?])?;
        let id = j.get_static(effect, "args")?;
        let mut entry = self.lease("capability", std::slice::from_ref(&id))?;
        let timer = self.timer(&slot)?;
        if !j.is_undefined(&timer) {
            let copy = self.host("copy", std::slice::from_ref(&entry))?;
            let context = self.host("copy", &[j.get_static(&entry, "context")?])?;
            j.set_static(&context, "signal", &j.get_static(&timer, "signal")?)?;
            j.set_static(&copy, "context", &context)?;
            entry = copy;
        }
        j.call_static(&self.field("around", "capabilities")?, "set", &[id, entry])?;
        let port = self.field("around", "port")?;
        if !j.is_undefined(&timer) && j.has(&j.get_static(first, "action")?, "invocation")? {
            j.call_static(
                &port,
                "watch",
                &[
                    slot,
                    j.get_static(&j.get_static(first, "action")?, "invocation")?,
                    timer,
                ],
            )?;
        }
        j.call_static(&port, "dispatch", &[j.get_static(first, "action")?])?;
        Ok(j.undefined())
    }
}
