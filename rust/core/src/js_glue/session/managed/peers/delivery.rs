use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn deliver_peer(&self, effect: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let member = self.method("links", "get", &[js.get_static(&effect, "peer")?])?;
        let work = self.method("pending", "get", &[js.get_static(&effect, "id")?])?;
        let previous = js.opt_get_static(&member, "tail")?;
        let route = self.policy(
            "teamPortPeerStart",
            js.record_static(&[
                ("effect", js.get_static(&effect, "kind")?),
                ("pending", js.boolean(!js.is_undefined(&work))),
                ("capability", js.opt_get_static(&member, "kind")?),
                ("draining", js.boolean(!js.is_undefined(&previous))),
            ])?,
        )?;
        match js.text(&route).as_deref() {
            Some("retired") => Ok(()),
            Some("wait") => {
                let pending = self.host("waitForHost", &[previous, js.get_static(&work, "signal")?])?;
                let retry = self.bind(&[effect], |s, a| {
                    s.deliver_peer(s.arg(a, 0))?;
                    Ok(s.team.js.undefined())
                })?;
                js.call_static(&pending, "then", &[retry, js.get_static(&self.team.host, "ignore")?])?;
                Ok(())
            }
            _ => {
                let target = member.clone();
                self.track_peer(&member, js.truthy(&js.get_static(&route, "track")?), || {
                    self.task(move |s, job| s.run_delivery(job, [effect, route, target, work]))
                })
            }
        }
    }

    async fn run_delivery(self, job: Scope<J>, [effect, route, target, work]: [J::Value; 4]) -> JsResult<J> {
        let js = self.team.js;
        let signal = js.get_static(&work, "signal")?;
        match self.perform_peer(job, &effect, [route, target, work, signal]).await {
            Ok(value) => Ok(value),
            Err(e) => {
                let cause = js.caught(e)?;
                self.peer_error(
                    [js.get_static(&effect, "id")?, js.get_static(&effect, "peer")?],
                    "threw",
                    cause,
                )
            }
        }
    }
    async fn perform_peer(
        &self,
        job: Scope<J>,
        effect: &J::Value,
        [route, member, work, signal]: [J::Value; 4],
    ) -> JsResult<J> {
        let js = self.team.js;
        js.call_static(&signal, "throwIfAborted", &[])?;
        if js.has(&route, "message")? {
            return Err(js.throw(js.new_instance("Error", &[js.get_static(&route, "message")?])?));
        }
        let receipt = if js.equal(&js.get_static(&route, "port")?, &js.string("inject")) {
            let target = js.get_static(&member, "session")?;
            let inject = js.get_static(&target, "inject")?;
            let message = self.host("deepFreeze", &[js.get_static(effect, "message")?])?;
            js.invoke(&inject, &target, &[message])
                .or_else(|e| js.member_failure(&inject, "target.session.inject", e))?;
            js.record_static(&[("kind", js.string("injected"))])?
        } else {
            js.set_static(&work, "started", &js.boolean(true))?;
            self.call(
                "publish",
                &[js.record_static(&[
                    ("type", js.string("member-run-start")),
                    ("member", js.get_static(&member, "name")?),
                ])?],
            )?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            let send = js.get_static(&member, "send")?;
            let input = self.host("input", &[js.get_static(effect, "input")?, signal])?;
            let request = js.invoke(&send, &member, &[input])?;
            let result = job.wait_result(Ok(request)).await?;
            js.record_static(&[("kind", js.string("returned")), ("result", result)])?
        };
        self.settle_peer([
            js.get_static(effect, "id")?,
            js.get_static(effect, "peer")?,
            receipt,
            js.undefined(),
        ])
    }

    pub(super) fn peer_error(&self, [id, peer]: [J::Value; 2], kind: &str, cause: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let receipt = js.record_static(&[
            ("kind", js.string(kind)),
            ("error", self.host("messageOf", from_ref(&cause))?),
        ])?;
        self.settle_peer([id, peer, receipt, cause])
    }
    fn settle_peer(&self, [id, peer, receipt, cause]: [J::Value; 4]) -> JsResult<J> {
        let js = self.team.js;
        let work = self.method("pending", "get", from_ref(&id))?;
        let member = self.method("links", "get", from_ref(&peer))?;
        if js.is_undefined(&work) {
            return Ok(js.undefined());
        }
        self.drop_work(&id, &work)?;
        let result = js.get_static(&work, "result")?;
        let finish = || {
            self.peer_lookup(&member, false)?;
            js.set_static(&receipt, "stamp", &self.host("runStamp", &[])?)?;
            let publication = self.host(
                "finishPeerSend",
                &[
                    self.get("engine")?,
                    id.clone(),
                    peer.clone(),
                    receipt.clone(),
                    js.get_static(&work, "started")?,
                ],
            )?;
            if js.equal(&publication, &js.null()) {
                return js.call_static(&result, "reject", from_ref(&cause));
            }
            if js.equal(&js.get_static(&publication, "completion")?, &js.string("acknowledge")) {
                self.confirm_after_release([id, peer], &member, &result)?;
            }
            self.publish_peer(&publication, &result, [js.get_static(&member, "name")?, cause.clone()])
        };
        let e = match finish() {
            Ok(ready) => return Ok(ready),
            Err(e) => e,
        };
        {
            let error = js.caught(e)?;
            let action = self.policy("teamPortPeerFailure", js.get_static(&receipt, "kind")?)?;
            js.call_static(
                &result,
                "reject",
                &[if js.equal(&action, &js.string("cause")) {
                    cause
                } else {
                    error
                }],
            )?;
        }
        Ok(js.undefined())
    }
    // The transport's tail and the caller's result are different promises. Release the
    // successor from the first and resume the mailbox from the caller's continuation.
    fn confirm_after_release(&self, ids: [J::Value; 2], member: &J::Value, result: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let [id, peer] = ids;
        let transport = js.get_static(member, "tail")?;
        let released = self.host("waitForHost", &[transport])?;
        let confirm = self.bind(&[id, peer, result.clone()], |s, a| {
            let js = s.team.js;
            let reply = s.arg(a, 2);
            let ack = js.record_static(&[("kind", js.string("acknowledged"))])?;
            let publication = s.host(
                "finishPeerSend",
                &[s.get("engine")?, s.arg(a, 0), s.arg(a, 1), ack, js.boolean(false)],
            )?;
            if js.equal(&publication, &js.null()) {
                return js.call_static(&reply, "reject", &[s.host("detachedPeer", &[])?]);
            }
            s.publish_peer(&publication, &reply, [js.undefined(), js.undefined()])
        })?;
        let pending = js.call_static(&released, "then", &[confirm])?;
        js.call_static(&pending, "catch", &[js.get_static(result, "reject")?])?;
        Ok(())
    }

    fn publish_peer(&self, publication: &J::Value, result: &J::Value, [member, cause]: [J::Value; 2]) -> JsResult<J> {
        let js = self.team.js;
        let [event, error, wake, ready] = js.read_slots(publication, ["event", "error", "wake", "ready"])?;
        match js.text(&event).as_deref() {
            Some("member-run-end") => {
                self.call("publish", &[js.record_static(&[("type", event), ("member", member)])?])?;
            }
            Some("member-run-error") => {
                self.call(
                    "publish",
                    &[js.record_static(&[("type", event), ("member", member), ("error", error.clone())])?],
                )?;
            }
            _ => {}
        }
        match js.text(&js.get_static(publication, "completion")?).as_deref() {
            Some("acknowledge") => return Ok(ready),
            Some("accept") => {
                let message = self.host("deepFreeze", &[js.get_static(publication, "accepted")?])?;
                self.call(
                    "publish",
                    &[js.record_static(&[("type", js.string("message-accepted")), ("message", message.clone())])?],
                )?;
                let resolve = js.get_static(result, "resolve")?;
                let sent = self.host("deepFreeze", &[self.host("sentMessage", &[message])?])?;
                js.invoke(&resolve, result, &[sent])?;
            }
            Some("rejectCause") => {
                js.call_static(result, "reject", &[cause])?;
            }
            Some("rejectResult") => {
                js.call_static(result, "reject", &[js.new_instance("Error", &[error])?])?;
            }
            _ => {}
        }
        // Ready is a finally action. Capture an exception before reentering JS.
        let failure = if js.truthy(&wake) {
            self.wake_peer(wake).err().map(|e| js.caught(e)).transpose()?
        } else {
            None
        };
        if js.truthy(&ready) {
            self.deliver_peer(ready)?;
        }
        if let Some(error) = failure {
            return Err(js.throw(error));
        }
        Ok(js.undefined())
    }
}
