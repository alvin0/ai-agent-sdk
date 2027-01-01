use super::{Js, JsResult, Live, from_ref};
use crate::team::teardown::{self, Close, Stop, TeamClose, WorkerClose, WorkerStep};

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
        let reason = self.reason(self.arg(a, 1), teardown::CANCEL)?;
        self.task(move |s, job| s.do_cancel(job, name, reason))
    }
    fn reason(&self, given: J::Value, message: &'static str) -> JsResult<J> {
        let js = self.team.js;
        if js.is_undefined(&given) {
            js.new_instance("Error", &[js.string(message)])
        } else {
            Ok(given)
        }
    }
    pub(super) fn cancels_through_host(&self) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.call("hostCancels", &[])?))
    }
    /// Tell the host's own `cancel`. The worker ends whatever that answers.
    pub(super) fn cancel_through_host(&self, name: J::Value, reason: J::Value) -> JsResult<J> {
        self.tell_host(name, reason, Live::closed_in_time)
    }
    fn tell_host(
        &self,
        name: J::Value,
        reason: J::Value,
        limit: impl FnOnce(&Live<J>, J::Value) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        self.task(move |s, job| async move {
            let js = s.team.js;
            let result = async {
                // int32y run-managed-team.ts:378
                let told = js.call_labeled(&s.get("surface")?, ("cancel", "surface.cancel"), &[name, reason])?;
                job.wait_result(Ok(limit(&s, told)?)).await
            }
            .await;
            if let Err(error) = result {
                js.caught(error)?;
            }
            s.empty()
        })
    }
    pub(super) fn cancel_all(&self, reason: &J::Value) -> JsResult<J, Vec<J::Value>> {
        if !self.cancels_through_host()? {
            return Ok(Vec::new());
        }
        self.cancel_each(&self.spread(&self.method("capabilities", "keys", &[])?)?, reason)
    }
    /// The answers of the host for the workers that have joined the team.
    pub(super) fn cancel_each(&self, ids: &[J::Value], reason: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.team.js;
        TeamClose::notify(
            self.cancels_through_host()?,
            ids,
            |id| {
                js.opt_get_static(&self.slot(id)?, "prepared")
                    .map(|slot| !js.nullish(&slot))
            },
            |id| self.cancel_through_host(self.name_of(id)?, reason.clone()),
        )
    }
    async fn do_cancel(self, job: super::Scope<J>, name: J::Value, reason: J::Value) -> JsResult<J> {
        use crate::team::coordination::leases::Route;
        let operation = match self.route(&name)? {
            Route::Lead => self.cancel_lead(reason)?.unwrap_or_else(|| self.team.js.undefined()),
            Route::Hosted => self.method("linked", "cancel", &[name, reason])?,
            Route::Worker => {
                let id = self.local_id(&name, "member")?;
                let scope = self.method("closing", "get", from_ref(&id))?;
                let closing = !self.team.js.is_undefined(&scope);
                match teardown::stop(closing, !closing && self.runs_for_message(&id)?) {
                    Stop::Close => self.cancel_once(&scope, id, reason)?,
                    Stop::Interrupt => self.method("effects", "cancel", &[id, reason])?,
                    Stop::Keep => return self.empty(),
                }
            }
        };
        job.wait_result(Ok(operation)).await?;
        self.empty()
    }
    fn runs_for_message(&self, id: &J::Value) -> JsResult<J, bool> {
        let js = self.team.js;
        Ok(js.truthy(&js.opt_get_static(&self.method("memberEntries", "get", from_ref(id))?, "wake")?))
    }
    fn cancel_once(&self, scope: &J::Value, id: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let current = js.get_static(scope, "cancellation")?;
        if !js.nullish(&current) {
            return Ok(current);
        }
        let task = self.task(move |s, job| s.finish_cancel(job, id, reason))?;
        js.set_static(scope, "cancellation", &task)?;
        Ok(task)
    }
    async fn finish_cancel(self, job: super::Scope<J>, id: J::Value, reason: J::Value) -> JsResult<J> {
        let mut close = WorkerClose::default();
        while let Some(step) = close.next(true, || self.terminal(), || self.cancels_through_host())? {
            match step {
                WorkerStep::Cancel => {
                    self.method("team", "beginCloseWorker", from_ref(&id))?;
                    let cancel = self.method("effects", "cancel", &[id.clone(), reason.clone()])?;
                    job.wait_result(Ok(cancel)).await?;
                }
                WorkerStep::EndLifecycle => {
                    self.end_worker(&job, &id).await?;
                }
                WorkerStep::Settle { retain: true } => return self.method("team", "cancelMember", &[id]),
                WorkerStep::Settle { retain: false } => return self.method("team", "closeWorker", &[id]),
            }
        }
        self.empty()
    }
    async fn end_worker(&self, job: &super::Scope<J>, id: &J::Value) -> JsResult<J, ()> {
        self.method("team", "detachWorker", from_ref(id))?;
        let ended = self.end_member(from_ref(id))?;
        if !self.team.js.is_undefined(&ended) {
            job.wait_result(Ok(ended)).await?;
        }
        Ok(())
    }
    /// Without a name the host has no worker that it could cancel.
    pub(super) fn start_close(&self, id: J::Value, name: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let current = self.method("closing", "get", from_ref(&id))?;
        let pending = js.opt_get_static(&current, "task")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        let scope = js.object()?;
        self.method("closing", "set", &[id.clone(), scope.clone()])?;
        let plan = Close::plan(
            !js.is_undefined(&name),
            || self.cancels_through_host(),
            || self.runs_for_message(&id),
        )?;
        let start = match plan {
            Close::Local => self.cancel_once(&scope, id.clone(), reason.clone())?,
            Close::Host => self.tell_host(name, reason.clone(), |_, told| Ok(told))?,
            Close::Both => {
                let closed = self.cancel_once(&scope, id.clone(), reason.clone())?;
                let told = self.cancel_through_host(name, reason.clone())?;
                self.all("all", js.array(&[closed, told])?)?
            }
            Close::Surface => {
                let surface = self.get("surface")?;
                js.call_labeled(&surface, ("cancel", "surface.cancel"), &[name, reason.clone()])?
            }
        };
        let cancel = self.bind(&[scope.clone(), id.clone(), reason], |s, a| {
            s.cancel_once(&s.arg(a, 0), s.arg(a, 1), s.arg(a, 2))
        })?;
        let cancelled = js.call_static(&start, "then", &[cancel])?;
        let remove = self.bind(from_ref(&id), |s, a| {
            if teardown::should_remove(s.cancels_through_host()?, || s.terminal())? {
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
    pub(super) fn closed_in_time(&self, pending: J::Value) -> JsResult<J> {
        let timeout = self
            .team
            .js
            .record_static(&[("timeoutMs", self.get("closeTimeoutMs")?)])?;
        self.host("waitClose", &[pending, timeout])
    }
    pub(super) fn close_worker(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(a, 0);
        let reason = self.reason(self.arg(a, 1), teardown::CLOSE)?;
        self.task(move |s, job| async move {
            let view = s.lookup(&name)?;
            let member = js.get_static(&view, "member")?;
            let previous = js.get_static(&js.get_static(&view, "worker")?, "status")?;
            let pending = s.start_close(member.clone(), name, reason)?;
            job.wait_result(Ok(s.closed_in_time(pending.clone())?)).await?;
            // A settled close removes its task before its waiters resume.
            // Report a timeout only for this task, never a replacement.
            let current = s.method("closing", "get", from_ref(&member))?;
            if js.equal(&pending, &js.opt_get_static(&current, "task")?) && !s.terminal()? {
                s.method("team", "closeWorker", &[member, js.boolean(true)])?;
            }
            Ok(previous)
        })
    }
}
