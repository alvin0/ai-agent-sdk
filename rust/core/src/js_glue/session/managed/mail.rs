use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::{promise::adopt, tool_flow::require_destructurable};
use crate::run_engine::team_decisions::{delivery_lease, publish_delivery};

impl<J: Js> Live<J> {
    pub(super) fn send(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        adopt(js, || {
            let input = self.arg(a, 0);
            let staged = self.method("reserved", "get", from_ref(&input))?;
            if !js.is_undefined(&staged) {
                return Ok(staged);
            }
            require_destructurable(js, &input, "signal", "input")?;
            let signal = js.get_static(&input, "signal")?;
            let request = js.object()?;
            js.copy_except(&request, &input, &["signal"])?;
            self.signal()?;
            self.check(&signal)?;
            let update = self.host("sendMail", &[self.get("engine")?, request])?;
            if js.has(&update, "kind")? {
                return self.method("linked", "send", &[update, signal]);
            }
            let event = js.get_static(&update, "event")?;
            if !js.is_undefined(&event) {
                self.event(&event)?;
            }
            self.wakes(&update)?;
            self.activate_all(&js.get_static(&update, "ready")?)?;
            self.frozen(js.get_static(&update, "receipt")?)
        })
    }
    pub(super) fn followup(&self, a: &[J::Value]) -> JsResult<J> {
        let request = self.message(
            (self.arg(a, 0), self.arg(a, 1), self.arg(a, 2)),
            self.plan("followup")?,
            self.arg(a, 3),
        )?;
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
            self.wake_lead(&[])?;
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
            self.cancel_effect(&[id])?;
        }
        for id in self.list(update, "prepareSetups")? {
            self.ignore(&self.ensure(&[id])?)?;
        }
        for id in self.list(update, "removed")? {
            self.forget(&[id])?;
        }
        for row in self.list(update, "activations")? {
            self.rearm(&row)?;
        }
        if js.truthy(&js.get_static(update, "wakeLead")?) {
            self.wake_lead(&[])?;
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
    async fn do_deliver_mail(self, job: super::Scope<J>, mail: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let mut sends = Vec::new();
        for row in js.elements(&mail)? {
            sends.push(self.task(move |s, job| async move { s.deliver_row(&job, row).await })?);
        }
        let all = js.call_static(&js.global_value("Promise")?, "all", &[js.array(&sends)?])?;
        let replies = job.wait_result(Ok(all)).await?;
        if delivery_lease([js.truthy(&js.get_static(&self.stopped()?, "aborted")?)]) == "discard" {
            return js.array(&[]);
        }
        self.method("team", "finishMail", &[replies])
    }
    async fn deliver_row(&self, job: &Scope<J>, row: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let ticket = js.get_static(&row, "ticket")?;
        let parts = (
            js.get_static(&row, "from")?,
            js.get_static(&row, "target")?,
            js.get_static(&row, "message")?,
        );
        let receipt = js.get_static(&row, "receipt")?;
        let req = self.message(parts, self.get("deliveryMode")?, js.undefined())?;
        self.method("reserved", "set", &[req.clone(), receipt])?;
        let result = async {
            // int32y run-managed-team.ts:269
            let sent = js.call_labeled(
                &self.get("surface")?,
                ("sendMessage", "surface.sendMessage"),
                from_ref(&req),
            )?;
            job.wait_result(Ok(sent)).await
        }
        .await;
        let reply = (|| match result {
            Ok(_) => js.record_static(&[("ticket", ticket)]),
            Err(e) => js.record_static(&[("ticket", ticket), ("error", self.host("messageOf", &[js.caught(e)?])?)]),
        })();
        self.method("reserved", "delete", &[req])?;
        reply
    }
    pub(super) fn deliver(&self, entry: J::Value, send: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        self.task(move |s, job| async move {
            let delivery = js.get_static(&entry, "delivery")?;
            if js.is_undefined(&delivery) {
                return s.empty();
            }
            let member = js.get_static(&entry, "member")?;
            let worker = js.get_static(&entry, "worker")?;
            let parts = (
                s.get("leadName")?,
                js.get_static(&worker, "name")?,
                js.get_static(&worker, "task")?,
            );
            let message = s.message(parts, s.get("deliveryMode")?, signal.clone())?;
            s.method("reserved", "set", &[message.clone(), delivery])?;
            let result = async {
                // int32y run-managed-team.ts:292
                let sending = js.call_labeled(&send, ("call", "send.call"), &[s.get("surface")?, message.clone()])?;
                let wait = s.wait(sending.clone(), s.stopped()?)?;
                job.wait_result(Ok(wait)).await?;
                job.wait_result(Ok(sending)).await?;
                s.check(&signal)?;
                s.signal()
            }
            .await;
            s.method("reserved", "delete", &[message])?;
            let dependency = s.finish_delivery(member, result.is_ok())?;
            result?;
            if js.nullish(&dependency) {
                return s.empty();
            }
            let replies = job.wait_result(Ok(s.deliver_mail(js.array(&[dependency])?)?)).await?;
            js.get_static(&replies, "0")
        })
    }
    fn finish_delivery(&self, id: J::Value, accepted: bool) -> JsResult<J> {
        if self.terminal()? {
            return self.empty();
        }
        let js = self.team.js;
        let reply = self.host("finishDelivery", &[self.get("engine")?, id, js.boolean(accepted)])?;
        let dependency = js.get_static(&reply, "dependency")?;
        self.timeline(&js.get_static(&reply, "timeline")?)?;
        let fault = js.get_static(&reply, "fault")?;
        if publish_delivery([self.terminal()?, !js.is_undefined(&fault), accepted]) == "reject" {
            return Err(js.throw(js.new_instance("Error", &[js.get_static(&fault, "message")?])?));
        }
        Ok(dependency)
    }
}
