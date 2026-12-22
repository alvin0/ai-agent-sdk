use super::{Js, JsResult, Scope, Settlements, promise};
use crate::js_glue::team_signals::{abortable, combine};

impl<J: Js> Settlements<J> {
    pub(super) fn pending(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("pendingReports")?, method, args)
    }

    pub(super) fn is_pending(&self, worker: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.pending("has", std::slice::from_ref(worker))?))
    }

    pub(super) fn pending_size(&self) -> JsResult<J> {
        self.js.get(&self.get("pendingReports")?, "size")
    }

    pub(super) fn has_pending(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.pending_size()?))
    }

    pub(super) fn queue(&self, worker: J::Value, outcome: J::Value) -> JsResult<J, ()> {
        self.pending("set", &[worker, outcome])?;
        Ok(())
    }

    pub(super) fn resume_captured(&self, targets: J::Value) -> JsResult<J> {
        let js = self.js;
        let released = js.call(
            &self.internal()?,
            "takeReleasedClaims",
            &[self.host("leadName")?, targets.clone()],
        )?;
        for name in js.elements(&targets)? {
            let worker = js.call(&self.host("workers")?, "get", std::slice::from_ref(&name))?;
            if js.is_undefined(&worker) {
                continue;
            }
            let mut outcome = js.call(&released, "get", &[name])?;
            if js.nullish(&outcome) {
                outcome = self.pending("get", std::slice::from_ref(&worker))?;
            }
            self.queue(worker, outcome)?;
        }
        self.resume_reports()
    }

    pub(super) fn track_batch(&self, coverage: J::Value) -> JsResult<J> {
        let js = self.js;
        let notices = self.get("batchNotices")?;
        let publish = self.bind(|state, [coverage, _]| state.batch_coverage(coverage))?;
        let task = js.call(&coverage, "then", &[publish])?;
        let ticket = js.object()?;
        let callback = js.function(move |[notices, ticket, _]| {
            js.call(&notices, "delete", &[js.get(&ticket, "notice")?])?;
            Ok(js.undefined())
        })?;
        let forget = js.bind_private(&callback, &[js.undefined(), notices.clone(), ticket.clone()])?;
        let notice = js.call(&task, "finally", &[forget])?;
        js.set(&ticket, "notice", &notice)?;
        js.call(&notices, "add", &[notice])?;
        Ok(js.undefined())
    }

    pub(super) fn resume_reports(&self) -> JsResult<J> {
        let js = self.js;
        if !self.has_pending()? {
            return Ok(js.undefined());
        }
        let deferred = self.get("deferredFlush")?;
        if js.is_undefined(&deferred) {
            return self.defer_reports();
        }
        let resume = self.bind(|state, _| state.defer_reports())?;
        js.call(&deferred, "then", &[resume])?;
        Ok(js.undefined())
    }

    pub(super) fn defer_reports(&self) -> JsResult<J> {
        let js = self.js;
        if !js.is_undefined(&self.get("deferredFlush")?) {
            return Ok(js.undefined());
        }
        let host_signal = self.host("signal")?;
        if js.truthy(&js.get(&host_signal, "aborted")?) {
            return Ok(js.undefined());
        }
        let signal = combine(js, &[host_signal, self.host_call("invocationSignal", &[])?])?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            return Ok(js.undefined());
        }
        let lead = self.host_call("lead", &[])?;
        let idle = abortable(js, js.call(&lead, "whenIdle", std::slice::from_ref(&signal))?, &signal)?;
        let state = self.clone();
        let flush = js.function(move |[signal, _, _]| {
            let state = state.clone();
            promise(js, |scope| state.after_idle(scope, signal))
        })?;
        let flush = js.bind_private(&flush, &[js.undefined(), signal.clone()])?;
        let running = js.call(&idle, "then", &[flush])?;
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        let settled = js.call(&running, "catch", &[ignore])?;
        let finish = self.bind(|state, [signal, _]| {
            let js = state.js;
            state.set("deferredFlush", &js.undefined())?;
            if state.has_pending()? && !js.truthy(&js.get(&signal, "aborted")?) {
                state.defer_reports()?;
            }
            Ok(js.undefined())
        })?;
        let finish = js.bind_private(&finish, &[js.undefined(), signal])?;
        let deferred = js.call(&settled, "finally", &[finish])?;
        self.set("deferredFlush", &deferred)?;
        Ok(js.undefined())
    }

    async fn after_idle(self, scope: Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&signal, "throwIfAborted", &[])?;
        let pending = self.list(self.pending("keys", &[])?)?;
        if !js.truthy(&scope.wait_result(self.flush()).await?) {
            return Ok(js.undefined());
        }
        let mut owner = pending.first();
        for worker in &pending {
            if js.truthy(&js.get(worker, "leadDriven")?) {
                owner = Some(worker);
                break;
            }
        }
        if let Some(owner) = owner {
            self.wake(owner.clone())?;
        }
        Ok(js.undefined())
    }

    pub(super) async fn when_flushed(self, scope: Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let promise = js.global_value("Promise")?;
        let notices = js.array(&self.list(self.get("batchNotices")?)?)?;
        let batch = js.call(&promise, "all", &[notices])?;
        scope.wait_result(abortable(js, batch, &signal)).await?;
        loop {
            let mut current = self.get("deferredFlush")?;
            if js.nullish(&current) {
                current = js.call(&promise, "resolve", &[])?;
            }
            scope.wait_result(abortable(js, current, &signal)).await?;
            if js.is_undefined(&self.get("deferredFlush")?) {
                return Ok(js.undefined());
            }
        }
    }
}
