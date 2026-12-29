use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::{promise::adopt, tool_flow::require_destructurable};
use crate::run_engine::team_decisions::delivery_lease;

impl<J: Js> Live<J> {
    pub(super) fn send(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        adopt(js, || {
            let input = self.arg(a, 0);
            let staged = self.method("reserved", "get", from_ref(&input))?;
            if !js.is_undefined(&staged) {
                js.set_static(&staged, "used", &js.boolean(true))?;
                return js.get_static(&staged, "receipt");
            }
            require_destructurable(js, &input, "signal", "input")?;
            let signal = js.get_static(&input, "signal")?;
            let request = js.object()?;
            js.copy_except(&request, &input, &["signal"])?;
            self.signal()?;
            self.check(&signal)?;
            let update = self.host("sendMail", &[self.get("engine")?, request])?;
            if js.has(&update, "fault")? {
                let fault = js.get_static(&update, "fault")?;
                return Err(js.throw(js.new_instance("TypeError", &[js.get_static(&fault, "message")?])?));
            }
            if js.has(&update, "kind")? {
                return self.method("linked", "send", &[update, signal]);
            }
            self.timeline(&js.get_static(&update, "timeline")?)?;
            self.wakes(&update)?;
            self.method("effects", "activateAll", &[js.get_static(&update, "ready")?])?;
            self.frozen(js.get_static(&update, "receipt")?)
        })
    }
    pub(super) fn followup(&self, a: &[J::Value]) -> JsResult<J> {
        let request = self.message(
            (self.arg(a, 0), self.arg(a, 1), self.arg(a, 2)),
            self.plan("followup")?,
            self.arg(a, 3),
        )?;
        if self.sends_through_host()? {
            return self
                .team
                .js
                .call_static(&self.get("surface")?, "sendMessage", &[request]);
        }
        self.send(&[request])
    }
    fn message(
        &self,
        (from, target, message): (J::Value, J::Value, J::Value),
        delivery: J::Value,
        signal: J::Value,
    ) -> JsResult<J> {
        let js = self.team.js;
        let req = js.record_static(&[
            ("from", from),
            ("target", target),
            ("message", message),
            ("delivery", delivery),
        ])?;
        if !js.is_undefined(&signal) {
            js.extend(&req, &[("signal", signal.clone())])?;
        }
        Ok(req)
    }
    fn after_mail(&self, a: &[J::Value]) -> JsResult<J> {
        if self.team.js.truthy(&self.arg(a, 0)) {
            self.wake_lead(a)?;
        }
        self.empty()
    }
    pub(super) fn wakes(&self, update: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let mail = js.get_static(update, "mail")?;
        if !js.is_undefined(&mail) {
            let after = js.get_static(update, "wakeAfterMail")?;
            let notify = self.bind(&[after], Self::after_mail)?;
            let task = js.call_static(&self.deliver_mail(mail)?, "then", &[notify])?;
            self.host("trackHost", &[self.get("deliveries")?, task])?;
        }
        for id in self.list(update, "cancelSetups")? {
            self.method("effects", "cancel", &[id])?;
        }
        for id in self.list(update, "prepareSetups")? {
            self.ignore(&self.method("effects", "ensure", &[id])?)?;
        }
        for id in self.list(update, "removed")? {
            self.forget(&[id])?;
        }
        for row in self.list(update, "activations")? {
            self.method("effects", "rearm", &[row])?;
        }
        let wake = js.get_static(update, "wakeLead")?;
        if js.truthy(&wake) {
            self.wake_lead(&[wake])?;
        }
        self.empty()
    }
    fn list(&self, update: &J::Value, key: &str) -> JsResult<J, Vec<J::Value>> {
        let js = self.team.js;
        let items = js.get(update, key)?;
        if js.truthy(&items) {
            js.elements(&items)
        } else {
            Ok(vec![])
        }
    }
    fn deliver_mail(&self, mail: J::Value) -> JsResult<J> {
        self.task(move |s, job| s.do_deliver_mail(job, mail))
    }
    async fn do_deliver_mail(self, job: Scope<J>, mail: J::Value) -> JsResult<J> {
        let js = self.team.js;
        for row in js.elements(&mail)? {
            let (reply, cause) = self.deliver_row(&job, &row, self.stopped()?).await?;
            if let Some(cause) = cause {
                self.keep_refusal(&row, &cause)?;
            }
            if delivery_lease([js.truthy(&js.get_static(&self.stopped()?, "aborted")?)]) == "discard" {
                break;
            }
            self.finish_row(reply)?;
        }
        self.empty()
    }
}

/// The application gets the error of its own sender back, not a copy of its text.
impl<J: Js> Live<J> {
    /// Equal messages have the order of their calls.
    fn keep_refusal(&self, row: &J::Value, cause: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        for call in js.elements(&self.get("sends")?)? {
            let mut same = js.is_undefined(&js.get_static(&call, "cause")?);
            for key in ["target", "message"] {
                same &= js.equal(&js.get_static(&call, key)?, &js.get_static(row, key)?);
            }
            if same {
                return js.set_static(&call, "cause", cause);
            }
        }
        Ok(())
    }
    /// Run a direct send of the host. The sender can refuse the message at once.
    pub(super) fn keep_send(&self, req: &J::Value, start: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        let js = self.team.js;
        let call = js.object()?;
        js.spread(&call, req.clone())?;
        let mut sends = js.elements(&self.get("sends")?)?;
        sends.push(call.clone());
        self.put("sends", js.array(&sends)?)?;
        let forget = self.bind(from_ref(&call), |s, a| {
            let mut sends = s.team.js.elements(&s.get("sends")?)?;
            sends.retain(|call| !s.team.js.equal(call, &s.arg(a, 0)));
            s.put("sends", s.team.js.array(&sends)?)?;
            s.empty()
        })?;
        let refuse = self.bind(&[call], |s, a| {
            let cause = s.team.js.get_static(&s.arg(a, 0), "cause")?;
            let error = if s.team.js.is_undefined(&cause) {
                s.arg(a, 1)
            } else {
                cause
            };
            Err(s.team.js.throw(error))
        })?;
        let settled = js.call_static(&adopt(js, start)?, "finally", &[forget])?;
        js.call_static(&settled, "catch", &[refuse])
    }
}

/// Whether the host has replaced `sendMessage` or `cancel` of the team that it shares.
impl<J: Js> Live<J> {
    pub(super) fn sends_through_host(&self) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.call("hostSends", &[])?))
    }
    /// Send one message through the sender of the host. The reply tells the team what came of it.
    pub(super) async fn deliver_row(
        &self,
        job: &Scope<J>,
        row: &J::Value,
        parent: J::Value,
    ) -> JsResult<J, (J::Value, Option<J::Value>)> {
        let js = self.team.js;
        let [ticket, from, target, message, receipt, timeout] =
            js.read_slots(row, ["ticket", "from", "target", "message", "receipt", "timeoutMs"])?;
        // Only a message of a tool has its own delivery, and the tool returns the answer of the sender.
        let delivery = js.get_static(row, "delivery")?;
        let answers = !js.is_undefined(&delivery);
        let delivery = if answers { delivery } else { self.get("deliveryMode")? };
        let scope = self.host("workerSetupScope", &[parent, timeout])?;
        let signal = js.get_static(&scope, "signal")?;
        let req = self.message((from, target, message), delivery, signal.clone())?;
        let known = !js.is_undefined(&receipt);
        let entry = js.record_static(&[("receipt", receipt), ("used", js.boolean(false))])?;
        // A worker that has left the team has no receipt, and the team refuses its message.
        if known {
            self.method("reserved", "set", &[req.clone(), entry.clone()])?;
        }
        let result = async {
            // int32y run-managed-team.ts:269
            let sent = js.call_labeled(
                &self.get("surface")?,
                ("sendMessage", "surface.sendMessage"),
                from_ref(&req),
            )?;
            self.sent_in_time(job, sent, &signal).await
        }
        .await;
        js.call_static(&scope, "dispose", &[])?;
        self.method("reserved", "delete", &[req])?;
        let (value, cause) = match result {
            Ok(value) if answers => (value, None),
            Ok(_) => (js.undefined(), None),
            Err(error) => (js.undefined(), Some(js.caught(error)?)),
        };
        let error = match &cause {
            Some(cause) => self.host("messageOf", from_ref(cause))?,
            None => js.undefined(),
        };
        let used = js.get_static(&entry, "used")?;
        let reply = js.record_static(&[("ticket", ticket), ("error", error), ("used", used), ("value", value)])?;
        Ok((reply, cause))
    }
    /// The answer of the sender. A signal that aborts ends the wait, and the sender may go on.
    async fn sent_in_time(&self, job: &Scope<J>, sent: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let sent = js.call_static(&js.global_value("Promise")?, "resolve", &[sent])?;
        let ignore = self.get("ignore")?;
        js.call_static(&sent, "then", &[ignore.clone(), ignore])?;
        let wait = self.host("waitForHost", &[sent.clone(), signal.clone()])?;
        job.wait_result(Ok(wait)).await?;
        self.check(signal)?;
        job.wait_result(Ok(sent)).await
    }
    /// Send what a worker needs before its run. The promise has `true` when the worker can run.
    pub(super) fn deliver_start(&self, member: J::Value, signal: J::Value) -> JsResult<J> {
        self.task(move |s, job| s.do_deliver_start(job, member, signal))
    }
    async fn do_deliver_start(self, job: super::Scope<J>, member: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let rows = self.host("stageStart", &[self.get("engine")?, member])?;
        if js.nullish(&rows) {
            return self.empty();
        }
        for row in js.elements(&rows)? {
            let (reply, _) = self.deliver_row(&job, &row, signal.clone()).await?;
            if self.terminal()? {
                return self.empty();
            }
            if self.aborted(&signal)? {
                // The run itself ends for the same reason, and it tells the team about that.
                js.set_static(&reply, "error", &js.undefined())?;
            }
            if !js.is_undefined(&self.finish_row(reply)?) {
                return self.empty();
            }
        }
        Ok(js.boolean(true))
    }
    /// The worker that cannot start because of this reply, or nothing.
    pub(super) fn finish_row(&self, reply: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let failed = self.method("team", "finishMail", &[js.array(&[reply])?])?;
        js.get_static(&failed, "0")
    }
}
