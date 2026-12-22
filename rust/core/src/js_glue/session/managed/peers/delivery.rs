use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn deliver_peer(&self, effect: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let member = self.method("links", "get", &[js.get(&effect, "peer")?])?;
        let work = self.method("pending", "get", &[js.get(&effect, "id")?])?;
        let previous = js.opt_get(&member, "tail")?;
        let route = self.policy(
            "teamPortPeerStart",
            js.record(&[
                ("effect", js.get(&effect, "kind")?),
                ("pending", js.boolean(!js.is_undefined(&work))),
                ("capability", js.opt_get(&member, "kind")?),
                ("draining", js.boolean(!js.is_undefined(&previous))),
            ])?,
        )?;
        match js.text(&route).as_deref() {
            Some("retired") => Ok(()),
            Some("wait") => {
                let pending = self.host("waitForHost", &[previous, js.get(&work, "signal")?])?;
                let retry = self.bind(&[effect], |s, a| {
                    s.deliver_peer(s.arg(a, 0))?;
                    Ok(s.team.js.undefined())
                })?;
                js.call(&pending, "then", &[retry, js.get(&self.team.host, "ignore")?])?;
                Ok(())
            }
            _ => {
                let target = member.clone();
                self.track_peer(&member, js.truthy(&js.get(&route, "track")?), || {
                    self.task(move |s, job| s.run_delivery(job, [effect, route, target, work]))
                })
            }
        }
    }

    async fn run_delivery(self, job: Scope<J>, [effect, route, target, work]: [J::Value; 4]) -> JsResult<J> {
        let js = self.team.js;
        let signal = js.get(&work, "signal")?;
        match self.perform_peer(job, &effect, [route, target, work, signal]).await {
            Ok(value) => Ok(value),
            Err(e) => {
                let cause = js.caught(e)?;
                self.peer_error([js.get(&effect, "id")?, js.get(&effect, "peer")?], "threw", cause)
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
        js.call(&signal, "throwIfAborted", &[])?;
        if js.has(&route, "message")? {
            return Err(js.throw(js.new_instance("Error", &[js.get(&route, "message")?])?));
        }
        let receipt = if js.equal(&js.get(&route, "port")?, &js.string("inject")) {
            let target = js.get(&member, "session")?;
            let inject = js.get(&target, "inject")?;
            let message = self.host("deepFreeze", &[js.get(effect, "message")?])?;
            js.invoke(&inject, &target, &[message])
                .or_else(|e| js.member_failure(&inject, "target.session.inject", e))?;
            js.record(&[("kind", js.string("injected"))])?
        } else {
            js.set(&work, "started", &js.boolean(true))?;
            self.call(
                "publish",
                &[js.record(&[
                    ("type", js.string("member-run-start")),
                    ("member", js.get(&member, "name")?),
                ])?],
            )?;
            js.call(&signal, "throwIfAborted", &[])?;
            let send = js.get(&member, "send")?;
            let input = self.host("input", &[js.get(effect, "input")?, signal])?;
            let request = js.invoke(&send, &member, &[input])?;
            let result = job.wait_result(Ok(request)).await?;
            js.record(&[("kind", js.string("returned")), ("result", result)])?
        };
        self.settle_peer([js.get(effect, "id")?, js.get(effect, "peer")?, receipt, js.undefined()])
    }

    pub(super) fn peer_error(&self, [id, peer]: [J::Value; 2], kind: &str, cause: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let receipt = js.record(&[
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
        let result = js.get(&work, "result")?;
        let finish = || {
            self.peer_lookup(&member, false)?;
            let publication = self.host(
                "finishPeerSend",
                &[
                    self.get("engine")?,
                    id,
                    peer,
                    receipt.clone(),
                    js.get(&work, "started")?,
                ],
            )?;
            if js.equal(&publication, &js.null()) {
                return js.call(&result, "reject", from_ref(&cause));
            }
            self.publish_peer(&publication, &result, [js.get(&member, "name")?, cause.clone()])
        };
        if let Err(e) = finish() {
            let error = js.caught(e)?;
            let action = self.policy("teamPortPeerFailure", js.get(&receipt, "kind")?)?;
            js.call(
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
    fn publish_peer(&self, publication: &J::Value, result: &J::Value, [member, cause]: [J::Value; 2]) -> JsResult<J> {
        let js = self.team.js;
        let [event, error, wake, ready] = js.read_slots(publication, ["event", "error", "wake", "ready"])?;
        match js.text(&event).as_deref() {
            Some("member-run-end") => {
                self.call("publish", &[js.record(&[("type", event), ("member", member)])?])?;
            }
            Some("member-run-error") => {
                self.call(
                    "publish",
                    &[js.record(&[("type", event), ("member", member), ("error", error.clone())])?],
                )?;
            }
            _ => {}
        }
        match js.text(&js.get(publication, "completion")?).as_deref() {
            Some("accept") => {
                let message = self.host("deepFreeze", &[js.get(publication, "accepted")?])?;
                self.call(
                    "publish",
                    &[js.record(&[("type", js.string("message-accepted")), ("message", message.clone())])?],
                )?;
                let resolve = js.get(result, "resolve")?;
                let sent = self.host("deepFreeze", &[self.host("sentMessage", &[message])?])?;
                js.invoke(&resolve, result, &[sent])?;
            }
            Some("rejectCause") => {
                js.call(result, "reject", &[cause])?;
            }
            Some("rejectResult") => {
                js.call(result, "reject", &[js.new_instance("Error", &[error])?])?;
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
