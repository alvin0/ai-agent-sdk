use super::{Js, JsResult, Live, Scope};
use crate::js_glue::promise::adopt;

impl<J: Js> Live<J> {
    pub(super) fn control_waits(&self) -> JsResult<J> {
        self.put("steering", self.host("newSteering", &[])?)?;
        self.callbacks(
            "controlWaits",
            &[
                ("steer", Self::steer_wait),
                ("interruptibleWait", |s, a| s.bind(&[s.arg(a, 0)], Self::interrupt_wait)),
                ("waitForSetups", Self::wait_setups),
                ("publicWaitMember", |s, a| {
                    s.bind(&[s.arg(a, 0)], |s, a| {
                        s.control_handles(Some(s.arg(a, 0)), a.get(1..).unwrap_or_default())
                    })
                }),
                ("waitForLocalEffect", |s, a| s.control_handles(None, a)),
            ],
        )
    }
    fn steer_wait(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let old = self.get("steering")?;
        self.put("steering", self.host("newSteering", &[])?)?;
        let abort = js.get_static(&old, "abort")?;
        let reason = js.new_instance("Error", &[self.policy("teamPortSteer", js.null())?])?;
        js.invoke(&abort, &old, &[reason])?;
        self.empty()
    }
    fn interrupt_wait(&self, a: &[J::Value]) -> JsResult<J> {
        let args = [self.arg(a, 0), self.arg(a, 1), self.arg(a, 2), self.arg(a, 3)];
        self.task(move |s, job| s.interrupt(job, args))
    }
    async fn interrupt(self, job: Scope<J>, [wait, ids, ms, signal]: [J::Value; 4]) -> JsResult<J> {
        let js = self.team.js;
        let interrupt = self.field("steering", "signal")?;
        let scope = self.host("steeringScope", &[signal.clone(), interrupt.clone()])?;
        let result = async {
            let pending = js
                .invoke(&wait, &js.undefined(), &[ids, ms, js.get_static(&scope, "signal")?])
                .or_else(|e| js.member_failure(&wait, "wait", e))?;
            job.wait_result(Ok(pending)).await
        }
        .await;
        let wake = match result {
            Ok(value) => Ok(value),
            Err(e) => self.interruption(&interrupt, &signal, Some(js.caught(e)?)),
        };
        js.call_static(&scope, "dispose", &[])?;
        let wake = wake?;
        let status = self.interruption(&interrupt, &signal, None)?;
        Ok(if js.is_undefined(&status) { wake } else { status })
    }
    fn interruption(&self, interrupt: &J::Value, signal: &J::Value, error: Option<J::Value>) -> JsResult<J> {
        let js = self.team.js;
        let first = js.get_static(interrupt, "aborted")?;
        let second = js.get_static(signal, "aborted")?;
        let own = if let Some(e) = &error {
            js.equal(e, &js.get_static(interrupt, "reason")?)
        } else {
            false
        };
        let action = self.policy(
            "teamPortInterrupt",
            js.array(&[first, second, js.boolean(error.is_some()), js.boolean(own)])?,
        )?;
        if let Some(e) = error
            && js.equal(&action, &js.string("throw"))
        {
            return Err(js.throw(e));
        }
        if js.equal(&action, &js.string("interrupted")) {
            Ok(action)
        } else {
            self.empty()
        }
    }
    fn join_targets(&self, mode: J::Value, items: J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !js.truthy(&js.get_static(&items, "length")?) {
            return self.empty();
        }
        self.all(
            if js.equal(&mode, &js.string("all")) {
                "allSettled"
            } else {
                "race"
            },
            items,
        )
    }
    fn wait_setups(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let mode = self.host("setupWait", &[])?;
        let mut items = Vec::new();
        for id in js.elements(&self.arg(a, 0))? {
            items.push(self.call("ensureSetup", &[id])?);
        }
        let deliveries = self.get("deliveries")?;
        let pending = if items.is_empty() && js.truthy(&js.get_static(&deliveries, "size")?) {
            // The message of a tool is on its way through the sender of the host.
            self.all("race", deliveries)?
        } else {
            self.join_targets(mode, js.array(&items)?)?
        };
        self.wait(pending, self.arg(a, 1))
    }
    fn wait_handle(&self, id: J::Value, external: bool, signal: J::Value) -> JsResult<J> {
        let linked = self.team.js.type_of(&id) == crate::js_glue::Type::String;
        match (linked, external) {
            (true, true) => Ok(id),
            (false, true) => self.name_of(&id),
            (true, false) => self.method("linked", "whenIdle", &[id, signal]),
            (false, false) => self.pending(&id),
        }
    }
    fn control_handles(&self, callback: Option<J::Value>, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        adopt(js, || {
            let mut handles = Vec::new();
            for id in js.elements(&self.arg(a, 0))? {
                handles.push(self.wait_handle(id, callback.is_some(), self.arg(a, 2))?);
            }
            let timing = self.arg(a, 1);
            let signal = self.arg(a, 2);
            self.task(move |s, job| s.wait_selected(job, callback, (handles, timing, signal)))
        })
    }
    async fn wait_selected(
        self,
        job: Scope<J>,
        callback: Option<J::Value>,
        (handles, timing, signal): (Vec<J::Value>, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.team.js;
        let s = self;
        let live: Vec<_> = handles
            .iter()
            .map(|handle| js.boolean(!js.is_undefined(handle)))
            .collect();
        let plan = s.policy(
            "teamPortControlWait",
            js.array(&[js.boolean(!js.equal(&timing, &js.null())), js.array(&live)?])?,
        )?;
        let mut items = Vec::new();
        for index in js.elements(&js.get_static(&plan, "indices")?)? {
            let index = crate::js_glue::executor_codec::effect_id(js, &index)?;
            let handle = usize::try_from(index)
                .ok()
                .and_then(|index| handles.get(index).cloned())
                .unwrap_or_else(|| js.undefined());
            items.push(if let Some(call) = &callback {
                js.invoke(call, &js.undefined(), &[handle, signal.clone()])
                    .or_else(|e| js.member_failure(call, "whenIdle", e))?
            } else {
                let ignore = s.get("ignore")?;
                js.call_static(&handle, "then", &[ignore.clone(), ignore])?
            });
        }
        let pending = s.join_targets(js.get_static(&plan, "mode")?, js.array(&items)?)?;
        if s.team.js.equal(&js.get_static(&plan, "clock")?, &js.string("observe")) {
            return s.wait(pending, signal);
        }
        s.deadline_wait(&job, pending, (timing, signal)).await
    }
    async fn deadline_wait(
        &self,
        job: &Scope<J>,
        pending: J::Value,
        (timing, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.team.js;
        js.call_labeled(&signal, ("throwIfAborted", "signal.throwIfAborted"), &[])?;
        // A host timer needs a whole number of at least one millisecond.
        let ms = (js.numeric(&timing).unwrap_or_default() + 0.5).floor().max(1.0);
        let scope = self.host("controlWaitScope", &[signal.clone(), js.number(ms)])?;
        let deadline = js.get_static(&scope, "deadline")?;
        let result = async {
            let wait = self.wait(pending, js.get_static(&scope, "signal")?)?;
            job.wait_result(Ok(wait)).await
        }
        .await;
        let answer = result.map(|_| js.undefined()).or_else(|e| {
            let error = js.caught(e)?;
            let facts = js.array(&[
                js.get_static(&deadline, "aborted")?,
                js.get_static(&signal, "aborted")?,
                js.boolean(js.equal(&js.get_static(&deadline, "reason")?, &error)),
            ])?;
            if js.equal(&self.policy("teamPortDeadline", facts)?, &js.string("throw")) {
                Err(js.throw(error))
            } else {
                Ok(js.string("timedOut"))
            }
        });
        js.call_static(&scope, "dispose", &[])?;
        answer
    }
    pub(super) fn wait_effect(&self, pending: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let signal = js.opt_get_static(&options, "signal")?;
        if let Err(stopped) = self.check(&signal) {
            if !js.nullish(&pending) {
                // Nobody waits for this promise any more, also when it fails.
                let ignore = self.get("ignore")?;
                js.call_static(&pending, "then", &[ignore.clone(), ignore])?;
            }
            return Err(stopped);
        }
        let timeout = self.host("waitDeadline", &[options])?;
        if js.is_undefined(&pending) {
            return js.call_static(&js.global_value("Promise")?, "resolve", &[]);
        }
        let then = js.get_static(&pending, "then")?;
        let ignore = self.get("ignore")?;
        let settle = js.get_static(&self.host("queueBindings", &[])?, "settleWait")?;
        let settled = js.invoke(
            &then,
            &pending,
            &[ignore.clone(), if js.truthy(&settle) { ignore } else { js.undefined() }],
        )?;
        if js.is_undefined(&signal) && js.is_undefined(&timeout) {
            Ok(settled)
        } else {
            self.host("waitForHost", &[settled, signal, timeout])
        }
    }
}
