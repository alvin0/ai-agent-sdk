use super::{Js, JsResult, Run, Scope, model::Stream, promise};
use crate::js_glue::iterable;

impl<J: Js> Run<J> {
    fn send_optional(&self, key: &'static str, packet: &J::Value, field: &'static str) -> JsResult<J, ()> {
        let j = self.h.j;
        let method = j.get_static(&self.delivery, key)?;
        if !j.nullish(&method) {
            j.invoke(&method, &self.delivery, &[j.get_static(packet, field)?])?;
        }
        Ok(())
    }
    pub(super) fn notify(&self, packet: &J::Value) -> JsResult<J, ()> {
        let j = self.h.j;
        if j.truthy(&j.get_static(&j.get_static(packet, "dispatch")?, "notify")?) {
            self.send_optional("notify", packet, "events")?;
        }
        Ok(())
    }
    fn publish(&self, packet: &J::Value, dispatch: &J::Value, publish: bool) -> JsResult<J> {
        let j = self.h.j;
        if publish {
            if j.truthy(&j.get_static(dispatch, "report")?) {
                self.send_optional("summaryReport", packet, "modelReport")?;
            }
            if j.truthy(&j.get_static(dispatch, "notify")?) {
                self.send_optional("notify", packet, "events")?;
            }
        }
        let object = j.get_static(&j.global()?, "Object")?;
        let assign = j.get_static(&object, "assign")?;
        j.invoke(
            &assign,
            &object,
            &[
                packet.clone(),
                j.record_static(&[
                    ("dispatch", dispatch.clone()),
                    ("next", j.get_static(dispatch, "next")?),
                ])?,
            ],
        )
    }
    async fn observe(&self, s: &Scope<J>, packet: &J::Value) -> JsResult<J> {
        let j = self.h.j;
        let observer = j.get_static(&self.effects, "observer")?;
        let dispatch = j.get_static(&observer, "dispatch")?;
        let replies = j.invoke(&dispatch, &observer, &[j.get_static(packet, "maintenanceObservation")?])?;
        let replies = if j.is_instance(&replies, &j.get_static(&j.global()?, "Promise")?)? {
            s.wait_result(Ok(replies)).await?
        } else {
            replies
        };
        let receipts = super::super::observation::receipts(j, &j.array(&[j.undefined(), replies])?)?;
        self.commit(&[("observations", receipts)])
    }
    fn forget(&self, d: &J::Value) -> JsResult<J, ()> {
        let j = self.h.j;
        let forget = j.get_static(d, "forget")?;
        if !j.nullish(&forget) {
            iterable::for_each(j, &forget, |span| {
                j.call_static(&j.get_static(&self.effects, "observer")?, "forgetSpan", &[span])?;
                Ok(())
            })?;
        }
        Ok(())
    }
    fn callback(model: Stream<J>, pull: bool, packet: J::Value, d: J::Value) -> JsResult<J> {
        let j = model.run.h.j;
        let pending = if pull {
            promise(j, move |scope| async move { model.pull(&scope).await })?
        } else {
            promise(j, move |scope| async move { model.estimate(&scope, packet, d).await })?
        };
        Ok(pending)
    }
    async fn consume(&self, s: &Scope<J>, mut action: J::Value, stream: Option<Stream<J>>) -> JsResult<J> {
        let j = self.h.j;
        loop {
            if self.is(&action, "op", "finish")? {
                return j.get_static(&action, "value");
            }
            let [packet, d] = j.read_slots(&j.get_static(&action, "args")?, ["0", "1"])?;
            self.forget(&d)?;
            let error = j.get_static(&d, "error")?;
            if j.truthy(&error) {
                return self.h.error("Error", &[error]);
            }
            if j.truthy(&j.get_static(&d, "open")?) {
                let open = j.get_static(&self.effects, "openScope")?;
                j.invoke(&open, &self.effects, &[j.get_static(&packet, "providerScope")?])?;
            }
            if self.is(&action, "op", "emit")? {
                return self.publish(&packet, &d, self.is(&action, "key", "publish")?);
            }
            if self.is(&action, "key", "observe")? {
                action = self.observe(s, &packet).await?;
                continue;
            }
            let Some(model) = stream.clone() else {
                return Err(j.error("Error", "Missing summary stream"));
            };
            let pull = self.is(&action, "key", "pull")?;
            if pull && j.truthy(&packet) {
                self.publish(&packet, &d, true)?;
            }
            let pending = Self::callback(model, pull, packet, d)?;
            action = s.wait_result(Ok(pending)).await?;
        }
    }
    pub(super) async fn receive(&self, s: &Scope<J>, action: J::Value, stream: Option<Stream<J>>) -> JsResult<J> {
        let run = self.clone();
        s.wait_result(promise(self.h.j, move |inner| async move {
            run.consume(&inner, action, stream).await
        }))
        .await
    }
    pub(super) async fn hook(&self, s: &Scope<J>, packet: J::Value, summary: J::Value) -> JsResult<J> {
        let run = self.clone();
        s.wait_result(promise(self.h.j, move |inner| async move {
            run.wave(&inner, packet, summary).await
        }))
        .await
    }
    async fn wave(&self, s: &Scope<J>, packet: J::Value, summary: J::Value) -> JsResult<J> {
        let h = &self.h;
        let j = h.j;
        let [dispatch, hook] = j.read_slots(&packet, ["dispatch", "hook"])?;
        let error = j.get_static(&dispatch, "hookError")?;
        let [wave, trigger] = j.read_slots(&hook, ["wave", "trigger"])?;
        if j.truthy(&error) {
            return h.error("Error", &[error]);
        }
        let registration = j.get_static(&self.delivery, "lifecycle")?;
        let callbacks = j.get_static(&registration, "callbacks")?;
        let mut fields = vec![
            ("trigger", trigger),
            ("conversationId", j.get_static(&h.owner, "conversationId")?),
        ];
        if !j.is_undefined(&j.get_static(&self.delivery, "runId")?) {
            fields.push(("runId", j.get_static(&self.delivery, "runId")?));
        }
        for key in ["turn", "step"] {
            let value = j.get_static(&hook, key)?;
            if !j.is_undefined(&value) {
                fields.push((key, value));
            }
        }
        if !j.is_undefined(&summary) {
            fields.push(("summary", summary));
        }
        let payload = j.record_static(&fields)?;
        let [background, complete] = j.read_slots(&registration, ["signal", "completeBackground"])?;
        let request = j.record_static(&[
            ("wave", wave),
            ("payload", payload),
            ("foreground", self.signal.clone()),
            ("background", background),
            ("completeBackground", complete),
            (
                "retain",
                j.function(move |_| Err(j.error("Error", "Unexpected compaction hook replacement")))?,
            ),
        ])?;
        let reply = s
            .wait_result(Ok(h.call("performLifecycleWave", &[callbacks, request])?))
            .await?;
        let aborted = j.get_static(&self.signal, "aborted")?;
        self.commit(&[("hook", reply), ("aborted", aborted)])
    }
    /// The observer of a run of its own hears of the hooks that ran.
    pub(super) async fn hear(&self, s: &Scope<J>) -> JsResult<J, ()> {
        let j = self.h.j;
        let hear = j.get_static(&self.delivery, "hear")?;
        if !j.is_undefined(&hear) {
            s.wait_result(j.invoke(&hear, &j.undefined(), &[])).await?;
        }
        Ok(())
    }
}
