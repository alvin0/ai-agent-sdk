use super::{Js, JsResult, Live, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn end_member(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let slot = self.slot(&self.arg(a, 0))?;
        let prepared = js.opt_get_static(&slot, "prepared")?;
        if js.nullish(&prepared) {
            return self.empty();
        }
        let catalog = js.get_static(&prepared, "catalog")?;
        let hooks = js.get_static(&catalog, "lifecycle")?;
        if js.is_undefined(&hooks) {
            return self.empty();
        }
        js.set_static(&catalog, "lifecycle", &js.undefined())?;
        self.host(
            "endLifecycleEffect",
            &[
                js.call_static(&js.get_static(&slot, "transport")?, "data", &[])?,
                hooks,
                self.field("labels", "end")?,
                js.get_static(&js.get_static(&slot, "worker")?, "conversationId")?,
            ],
        )
    }
    pub(super) fn cancel(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.arg(a, 0);
        let reason = self.arg(a, 1);
        self.task(move |s, job| s.do_cancel(job, name, reason))
    }
    async fn do_cancel(self, job: super::Scope<J>, name: J::Value, reason: J::Value) -> JsResult<J> {
        let operation = match self.route(&name)? {
            "lead" => self.host("cancelOwnedSession", &[self.get("lead")?, reason])?,
            "hosted" => self.method("linked", "cancel", &[name, reason])?,
            _ => {
                let id = self.member(&name)?;
                let scope = self.method("closing", "get", from_ref(&id))?;
                if self.team.js.is_undefined(&scope) {
                    self.cancel_effect(&[id, reason])?
                } else {
                    self.cancel_once(&scope, id, reason)?
                }
            }
        };
        job.wait_result(Ok(operation)).await?;
        self.empty()
    }
    fn cancel_once(&self, scope: &J::Value, id: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let current = js.get_static(scope, "cancellation")?;
        if !js.nullish(&current) {
            return Ok(current);
        }
        let task = self.task(move |s, job| async move {
            s.method("team", "beginCloseWorker", from_ref(&id))?;
            let cancel = s.cancel_effect(&[id.clone(), reason])?;
            job.wait_result(Ok(cancel)).await?;
            if s.terminal()? {
                return s.empty();
            }
            let ended = s.end_member(from_ref(&id))?;
            if !js.is_undefined(&ended) {
                job.wait_result(Ok(ended)).await?;
            }
            if s.terminal()? {
                return s.empty();
            }
            let method = if s.team.js.truthy(&s.get("customCancel")?) {
                "cancelMember"
            } else {
                "closeWorker"
            };
            s.method("team", method, &[id])
        })?;
        js.set_static(scope, "cancellation", &task)?;
        Ok(task)
    }
    fn start_close(&self, id: J::Value, name: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let current = self.method("closing", "get", from_ref(&id))?;
        let pending = js.opt_get_static(&current, "task")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        let scope = js.object()?;
        self.method("closing", "set", &[id.clone(), scope.clone()])?;
        // int32y run-managed-team.ts:378
        let start = js.call_labeled(
            &self.get("surface")?,
            ("cancel", "surface.cancel"),
            &[name, reason.clone()],
        )?;
        let cancel = self.bind(&[scope.clone(), id.clone(), reason], |s, a| {
            s.cancel_once(&s.arg(a, 0), s.arg(a, 1), s.arg(a, 2))
        })?;
        let cancelled = js.call_static(&start, "then", &[cancel])?;
        let remove = self.bind(from_ref(&id), |s, a| {
            if s.team.js.truthy(&s.get("customCancel")?) && !s.terminal()? {
                let id = s.arg(a, 0);
                s.method("team", "remove", from_ref(&id))?;
                s.forget(&[id])?;
            }
            s.empty()
        })?;
        let removed = js.call_static(&cancelled, "then", &[remove])?;
        let done = self.bind(&[id], |s, a| s.method("closing", "delete", &[s.arg(a, 0)]))?;
        let task = js.call_static(&removed, "finally", &[done])?;
        js.set_static(&scope, "task", &task)?;
        Ok(task)
    }
    pub(super) fn close_worker(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(a, 0);
        let reason = self.arg(a, 1);
        self.task(move |s, job| async move {
            let view = s.lookup(&name)?;
            let member = js.get_static(&view, "member")?;
            let previous = js.get_static(&js.get_static(&view, "worker")?, "status")?;
            let pending = s.start_close(member, name, reason)?;
            let wait = s.wait_effect(pending, js.record_static(&[("timeoutMs", s.get("closeTimeoutMs")?)])?)?;
            job.wait_result(Ok(wait)).await?;
            Ok(previous)
        })
    }
}
