use super::{Js, JsResult, Live};
use crate::js_glue::Type;
use std::slice::from_ref;

impl<J: Js> Live<J> {
    pub(super) fn signal(&self) -> JsResult<J> {
        let js = self.team.js;
        // int32y run-managed-team.ts:206,296,321,332,421,461,484,493,508,591
        js.call_labeled(
            &self.stopped()?,
            ("throwIfAborted", "closed.signal.throwIfAborted"),
            &[],
        )
    }
    pub(super) fn steer(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.signal()?;
        self.method("lead", "inject", &[self.arg(args, 0)])?;
        self.method("team", "interruptLeadWait", &[])?;
        self.call("steer", &[])?;
        let labels = self.get("labels")?;
        if js.truthy(&js.get(&self.get("binding")?, "progress")?) {
            self.method("progress", "stop", &[js.get(&labels, "steer")?])?;
        }
        self.call("wakeLead", &[])?;
        js.get(&labels, "steered")
    }
    pub(super) fn run(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.signal()?;
        let observed = self.call("leadInvocation", &[self.arg(args, 1)])?;
        let signal = js.opt_get(&observed, "signal")?;
        let start = self.bind(&[self.arg(args, 0), observed.clone()], |s, a| {
            s.method("lead", "run", &[s.arg(a, 0), s.arg(a, 1)])
        })?;
        let pending = self.method("synthesis", "run", &[start, observed])?;
        if js.is_undefined(&signal) {
            return Ok(pending);
        }
        let progress = js.get(&self.get("binding")?, "progress")?;
        let aborted = js.get(&signal, "aborted")?;
        if !js.equal(&progress, &js.boolean(true)) || !js.equal(&aborted, &js.boolean(false)) {
            return Ok(pending);
        }
        let halt = self.bind(&[], |s, _| {
            s.method("progress", "stop", &[s.team.js.get(&s.get("labels")?, "abort")?])
        })?;
        // int32y run-managed-team.ts:427
        js.call_labeled(
            &signal,
            ("addEventListener", "signal.addEventListener"),
            &[
                js.string("abort"),
                halt.clone(),
                js.record(&[("once", js.boolean(true))])?,
            ],
        )?;
        let cleanup = self.bind(&[signal, halt], |s, a| {
            let js = s.team.js;
            // int32y run-managed-team.ts:428
            js.call_labeled(
                &s.arg(a, 0),
                ("removeEventListener", "signal.removeEventListener"),
                &[js.string("abort"), s.arg(a, 1)],
            )
        })?;
        js.call(&pending, "finally", &[cleanup])
    }
    pub(super) fn subscribe(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let observer = self.arg(args, 0);
        if js.type_of(&observer) != Type::Function {
            return Err(js.error("TypeError", "team observer must be a function"));
        }
        self.subscription(true, false)?;
        self.method("observers", "add", from_ref(&observer))?;
        self.bind(&[observer], |s, a| {
            let js = s.team.js;
            let removed = s.method("observers", "delete", &[s.arg(a, 0)])?;
            s.subscription(false, js.truthy(&removed))?;
            Ok(js.undefined())
        })
    }
    fn subscription(&self, add: bool, removed: bool) -> JsResult<J, ()> {
        let js = self.team.js;
        let empty = !js.truthy(&js.get(&self.get("observers")?, "size")?);
        let closed = !js.is_undefined(&self.get("terminal")?);
        let action = crate::run_engine::team_decisions::subscription([empty && add, empty && removed, closed]);
        if action != "none" {
            self.method("engine", "progressObserver", &[js.boolean(action == "enable")])?;
        }
        Ok(())
    }
    pub(super) fn dispose(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let pending = self.get("disposeTask")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        let reason = self.arg(args, 0);
        let opened = self.method("team", "beginDispose", &[js.boolean(!js.nullish(&reason))])?;
        let plan = js.get(&opened, "plan")?;
        let publish = js.get(&opened, "publish")?;
        let message = js.get(&plan, "reason")?;
        let cause = if js.equal(&message, &js.null()) {
            reason
        } else {
            js.new_instance("Error", &[message])?
        };
        if js.truthy(&js.get(&plan, "stopProgress")?) {
            self.method("progress", "stop", &[js.get(&self.get("labels")?, "stopProgress")?])?;
        }
        self.method("closed", "abort", from_ref(&cause))?;
        let transport = self.method("linked", "dispose", from_ref(&cause))?;
        let draining = self.method("effects", "dispose", &[cause])?;
        let workers = if js.truthy(&js.get(&plan, "endMembers")?) {
            let end = self.bind(&[], |s, _| s.call("endAll", &[s.bind(&[], Self::end_member)?]))?;
            js.call(&draining, "then", &[end])?
        } else {
            draining
        };
        let joined = self.call(
            "settle",
            &[
                transport,
                workers,
                self.method("lead", "close", &[])?,
                self.method("synthesis", "pending", &[])?,
            ],
        )?;
        let done = js.call(&joined, "then", &[self.bind(&[plan], Self::finish)?])?;
        js.set(&self.state, "disposeTask", &done)?;
        js.invoke(&publish, &js.undefined(), &[])?;
        self.get("disposeTask")
    }
    fn finish(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let link = js.get(&self.arg(args, 1), "0")?;
        let packet = self.method("team", "finishDispose", &[])?;
        self.method("capabilities", "clear", &[])?;
        js.set(&self.state, "terminal", &self.team.host("terminalView", &[packet])?)?;
        if js.equal(&js.get(&self.arg(args, 0), "propagate")?, &js.string("transport"))
            && js.equal(&js.get(&link, "status")?, &js.string("rejected"))
        {
            return Err(js.throw(js.get(&link, "reason")?));
        }
        Ok(js.undefined())
    }
}
