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

    async fn run_wake(self, job: Scope<J>, target: J::Value, wake: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let signal = js.get_static(&js.get_static(&target, "signal")?, "signal")?;
        let mut started = false;
        let run = async {
            let wait = js.call_labeled(
                &js.get_static(&target, "session")?,
                ("whenIdle", "target.session.whenIdle"),
                from_ref(&signal),
            )?;
            job.wait_result(Ok(wait)).await?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            let input = js.opt_call_labeled(
                &js.get_static(&target, "session")?,
                ("hasUnansweredInput", "target.session.hasUnansweredInput"),
                &[],
            )?;
            if js.equal(&self.policy("teamPortPeerInput", input)?, &js.string("run")) {
                started = true;
                self.call(
                    "publish",
                    &[js.record_static(&[
                        ("type", js.string("member-run-start")),
                        ("member", js.get_static(&target, "name")?),
                    ])?],
                )?;
                let session = js.get_static(&target, "session")?;
                let pending = js.call_labeled(
                    &session,
                    ("runPending", "target.session.runPending"),
                    &[js.record_static(&[("signal", signal.clone())])?],
                )?;
                let response = job.wait_result(Ok(pending)).await?;
                self.call(
                    "publish",
                    &[js.record_static(&[
                        ("type", js.string("member-run-end")),
                        ("member", js.get_static(&target, "name")?),
                        ("response", response),
                    ])?],
                )?;
            }
            Ok(())
        }
        .await;
        let failure = if let Err(e) = run {
            self.publish_wake_error(&target, [js.boolean(started), signal, js.caught(e)?])
                .err()
                .map(|e| js.caught(e))
                .transpose()?
        } else {
            None
        };
        self.finish_wake(target, wake)?;
        if let Some(e) = failure {
            return Err(js.throw(e));
        }
        Ok(js.undefined())
    }
    fn finish_wake(&self, target: J::Value, wake: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        // An observer may have synchronously detached this exact target.
        let closing = self.get("closing")?;
        let current = self.method("links", "get", &[js.get_static(&wake, "peer")?])?;
        if js.truthy(&self.policy(
            "teamPortPeerWake",
            js.array(&[closing, js.boolean(js.equal(&current, &target))])?,
        )?) {
            let next = self.host("finishPeerWake", &[self.get("engine")?, wake])?;
            if !js.equal(&next, &js.null()) {
                self.wake_peer(next)?;
            }
        }
        Ok(())
    }
    fn publish_wake_error(&self, target: &J::Value, [started, signal, error]: [J::Value; 3]) -> JsResult<J, ()> {
        let js = self.team.js;
        let kind = self.policy(
            "teamPortPeerEvent",
            js.array(&[started, js.get_static(&signal, "aborted")?])?,
        )?;
        if !js.nullish(&kind) {
            let member = js.get_static(target, "name")?;
            let event = if js.equal(&kind, &js.string("member-run-error")) {
                js.record_static(&[
                    ("type", kind),
                    ("member", member),
                    ("error", self.host("messageOf", &[error])?),
                ])?
            } else {
                js.record_static(&[("type", kind), ("member", member)])?
            };
            self.call("publish", &[event])?;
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
