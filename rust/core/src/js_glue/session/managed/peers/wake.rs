use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn wake_peer(&self, wake: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let member = self.method("links", "get", &[js.get_static(&wake, "peer")?])?;
        if js.equal(&self.peer_lookup(&member, true)?, &js.string("wake")) {
            let target = member.clone();
            self.track_peer(&member, false, || {
                self.task(move |s, job| s.run_wake(job, target, wake))
            })?;
        }
        Ok(())
    }

    async fn run_peer(&self, job: &Scope<J>, target: &J::Value, (name, signal): (&J::Value, &J::Value)) -> JsResult<J> {
        let js = self.team.js;
        let options = self.call("wakeInvocation", &[name.clone(), signal.clone()])?;
        if js.is_undefined(&js.get_static(&options, "onEvent")?) {
            js.set_static(&options, "onEvent", &js.get_static(&self.team.host, "ignore")?)?;
        }
        let session = js.get_static(target, "session")?;
        let pending = js.call_labeled(&session, ("runPending", "target.session.runPending"), &[options])?;
        let response = job.wait_result(Ok(pending)).await?;
        if !self.aborted(signal)? {
            let member = js.object()?;
            crate::js_glue::agent::record_wake(js, &member, &response)?;
            self.peer_outcome(name, js.get_static(&member, "outcome")?)?;
        }
        Ok(response)
    }
    async fn run_wake(self, job: Scope<J>, target: J::Value, wake: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let name = js.get_static(&target, "name")?;
        let (signal, scope) = self.wake_scope(js.get_static(&js.get_static(&target, "signal")?, "signal")?)?;
        let mut started = false;
        let run = async {
            let wait = js.call_labeled(
                &js.get_static(&target, "session")?,
                ("whenIdle", "target.session.whenIdle"),
                from_ref(&signal),
            )?;
            job.wait_result(Ok(wait)).await?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            self.absorb_wakes(&wake)?;
            let input = js.opt_call_labeled(
                &js.get_static(&target, "session")?,
                ("hasUnansweredInput", "target.session.hasUnansweredInput"),
                &[],
            )?;
            if js.equal(&self.policy("teamPortPeerInput", input)?, &js.string("run")) {
                started = true;
                self.wake_started(&name)?;
                let response = self.run_peer(&job, &target, (&name, &signal)).await?;
                self.wake_ended(&job, (name.clone(), self.aborted(&signal)?), Ok(response))
                    .await?;
            }
            Ok(())
        }
        .await;
        let failure = if let Err(e) = run {
            // A run that ends with an error has no last event.
            self.call("endWake", from_ref(&name))?;
            let cause = js.caught(e)?;
            if started && !self.aborted(&signal)? {
                let problem = self.host("messageOf", from_ref(&cause))?;
                self.peer_outcome(
                    &name,
                    js.record_static(&[("kind", js.string("failed")), ("message", problem)])?,
                )?;
            }
            self.publish_wake_error(name, [started, self.aborted(&signal)?], &cause)
                .err()
                .map(|e| js.caught(e))
                .transpose()?
        } else {
            None
        };
        let aborted = self.aborted(&signal)?;
        self.end_scope(scope)?;
        self.finish_wake(target, wake, aborted)?;
        if let Some(e) = failure {
            return Err(js.throw(e));
        }
        Ok(js.undefined())
    }
    fn peer_outcome(&self, name: &J::Value, outcome: J::Value) -> JsResult<J> {
        self.team.js.call_static(
            &self.field("settings", "commands")?,
            "recordMemberOutcome",
            &[name.clone(), outcome],
        )
    }

    /// The run that starts now reads every message that has arrived.
    fn absorb_wakes(&self, wake: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let absorb = js.record_static(&[
            ("peer", js.get_static(wake, "peer")?),
            ("id", js.get_static(wake, "id")?),
            ("absorb", js.boolean(true)),
        ])?;
        self.host("finishPeerWake", &[self.get("engine")?, absorb])
    }
    /// Give the wake back and start the one that waits. A wake that was cancelled takes that one along.
    fn finish_wake(&self, target: J::Value, wake: J::Value, aborted: bool) -> JsResult<J, ()> {
        let js = self.team.js;
        // An observer may have synchronously detached this exact target.
        let closing = self.get("closing")?;
        let current = self.method("links", "get", &[js.get_static(&wake, "peer")?])?;
        if js.truthy(&self.policy(
            "teamPortPeerWake",
            js.array(&[closing, js.boolean(js.equal(&current, &target))])?,
        )?) {
            let finish = |wake| self.host("finishPeerWake", &[self.get("engine")?, wake]);
            let mut next = finish(wake)?;
            while aborted && !js.equal(&next, &js.null()) {
                next = finish(next)?;
            }
            if !js.equal(&next, &js.null()) {
                self.wake_peer(next)?;
            }
        }
        Ok(())
    }
    pub(super) fn peer_idle(&self, args: &[J::Value]) -> JsResult<J> {
        let name = self.arg(args, 0);
        let signal = self.arg(args, 1);
        self.task(move |s, job| async move {
            s.check(&signal)?;
            let member = s.named_peer(name)?;
            s.await_peer(job, member, signal).await
        })
    }
    async fn await_peer(&self, job: Scope<J>, member: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        loop {
            let session = if js.equal(&js.get_static(&member, "kind")?, &js.string("attached")) {
                js.get_static(&member, "session")?
            } else {
                js.undefined()
            };
            let active = js.get_static(&member, "active")?;
            let busy = js.truthy(&js.get_static(&active, "size")?);
            let running = js.truthy(&js.opt_get_static(&session, "isRunning")?);
            let action = self.policy("teamPortPeerIdle", js.array(&[js.boolean(busy), js.boolean(running)])?)?;
            let wait = match js.text(&action).as_deref() {
                Some("deliveries") => {
                    let all = js.call_static(&js.global_value("Promise")?, "all", &[active])?;
                    self.host("waitForHost", &[all, signal.clone()])?
                }
                Some("idle") => js.call_labeled(&session, ("whenIdle", "session.whenIdle"), from_ref(&signal))?,
                _ => return Ok(js.undefined()),
            };
            job.wait_result(Ok(wait)).await?;
        }
    }
}
