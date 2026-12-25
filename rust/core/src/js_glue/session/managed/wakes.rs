//! Runs that the team starts itself. They report to the observer of the team,
//! and the team events show where such a run starts and how it ends.
use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::agent::response_failure;

impl<J: Js> Live<J> {
    /// Start the idle lead for a message. An input that comes right after the message
    /// starts the run instead, and that run reads the message too.
    pub(super) fn wake_lead(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        if js.truthy(&self.get("waking")?) || self.lead_unavailable()? {
            return self.empty();
        }
        self.put("waking", js.boolean(true))?;
        self.put("leadCancelled", js.boolean(false))?;
        let started = self.task(move |s, job| async move {
            let idle = s.method("lead", "whenIdle", &[]);
            let idle = job.wait_result(idle).await;
            // The observer of the team gets the end of one run before the next one starts.
            job.wait_result(s.last_wake()).await?;
            s.put("waking", js.boolean(false))?;
            idle?;
            if js.truthy(&s.get("leadCancelled")?) || s.lead_unavailable()? {
                return js.array(&[]);
            }
            js.array(&[s.wake_run(&[])?])
        })?;
        self.host("trackHost", &[self.get("deliveries")?, started.clone()])?;
        let pending = self.task(move |s, job| async move {
            let run = job.wait_result(Ok(started)).await?;
            match js.elements(&run)?.pop() {
                Some(run) => job.wait_result(Ok(run)).await,
                None => s.empty(),
            }
        })?;
        self.method("synthesis", "observeWake", from_ref(&pending))?;
        self.ignore(&pending)?;
        self.empty()
    }
    fn lead_unavailable(&self) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.field("lead", "isRunning")?) || self.aborted(&self.stopped()?)?)
    }
    /// Cancel the lead, and wait until a run that the team started has ended.
    pub(super) fn cancel_lead(&self, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        self.put("leadCancelled", js.boolean(true))?;
        let cancelled = self.host("cancelOwnedSession", &[self.get("lead")?, reason])?;
        let cancelled = self.all("allSettled", js.array(&[cancelled])?)?;
        self.task(move |s, job| async move {
            job.wait_result(Ok(cancelled)).await?;
            // A listener of the start cancels the run before its promise exists.
            job.wait_result(s.last_wake()).await
        })
    }
    /// The end of the last run that the team started for the lead, with or without an error.
    fn last_wake(&self) -> JsResult<J> {
        self.all("allSettled", self.team.js.array(&[self.get("leadWake")?])?)
    }
    fn start_wake(&self, name: &J::Value, options: J::Value) -> JsResult<J> {
        self.wake_started(name)?;
        if self.team.js.truthy(&self.get("leadCancelled")?) {
            return Err(self.team.js.error("Error", "The run of the lead was cancelled"));
        }
        self.method("lead", "runPending", &[options])
    }
    /// Let the lead answer what reached it between two inputs. The result is undefined
    /// when the team itself stopped the run.
    pub(super) fn wake_run(&self, a: &[J::Value]) -> JsResult<J> {
        let given = self.arg(a, 0);
        let (signal, scope) = self.wake_scope(given.clone())?;
        self.put("leadCancelled", self.team.js.boolean(false))?;
        let name = self.get("leadName")?;
        let options = self.call("wakeInvocation", &[name.clone(), signal.clone()])?;
        // An observer of the start can give the lead more input. This run reads it too.
        self.put("waking", self.team.js.boolean(true))?;
        let pending = self.start_wake(&name, options);
        self.put("waking", self.team.js.boolean(false))?;
        let run = self.task(move |s, job| async move {
            let result = job.wait_result(pending).await;
            let caller = s.aborted(&given)? || s.aborted(&s.stopped()?)?;
            let aborted = caller || s.aborted(&signal)? || s.team.js.truthy(&s.get("leadCancelled")?);
            let ended = s.wake_ended(&job, (name, aborted), result).await;
            s.end_scope(scope)?;
            if aborted && !caller { s.empty() } else { ended }
        })?;
        self.put("leadWake", run.clone())?;
        Ok(run)
    }
    /// The deadline of a wake is the one of the team, not the one of a worker.
    pub(super) fn wake_limit(&self) -> JsResult<J> {
        self.get("wakeLimit")
    }
    pub(super) fn wake_scope(&self, parent: J::Value) -> JsResult<J, (J::Value, Option<J::Value>)> {
        let js = self.team.js;
        let limit = self.wake_limit()?;
        if js.is_undefined(&limit) {
            return Ok((parent, None));
        }
        let scope = self.host("workerCallScope", &[parent, limit])?;
        Ok((js.get_static(&scope, "signal")?, Some(scope)))
    }
    pub(super) fn end_scope(&self, scope: Option<J::Value>) -> JsResult<J, ()> {
        if let Some(scope) = scope {
            self.team.js.call_static(&scope, "dispose", &[])?;
        }
        Ok(())
    }
    pub(super) fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        let js = self.team.js;
        Ok(js.truthy(&js.opt_get_static(signal, "aborted")?))
    }
    fn publish(&self, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let js = self.team.js;
        self.call("publish", &[js.freeze_object(js.record_static(fields)?)?])
    }
    pub(super) fn wake_started(&self, name: &J::Value) -> JsResult<J> {
        let kind = self.team.js.string("member-run-start");
        self.publish(&[("type", kind), ("member", name.clone())])
    }
    /// Publish the end of a wake, then its last run event, and give the result to the caller.
    pub(super) async fn wake_ended(
        &self,
        job: &Scope<J>,
        (name, aborted): (J::Value, bool),
        result: JsResult<J>,
    ) -> JsResult<J> {
        let js = self.team.js;
        let last = self.call("endWake", from_ref(&name))?;
        let response = match result {
            Ok(response) if aborted => {
                self.publish_wake_error(name, [true, true], &js.undefined())?;
                return Ok(response);
            }
            Ok(response) => response,
            Err(error) => {
                let error = js.caught(error)?;
                self.publish_wake_error(name, [true, aborted], &error)?;
                return Err(js.throw(error));
            }
        };
        let failure = response_failure(js, &response)?;
        let mut fields = vec![("type", js.string("member-run-end")), ("member", name)];
        if !js.is_undefined(&failure) {
            fields = vec![
                ("type", js.string("member-run-error")),
                fields.swap_remove(1),
                ("error", failure),
            ];
        }
        fields.push(("response", response.clone()));
        self.publish(&fields)?;
        if !js.is_undefined(&last) {
            job.wait_result(js.invoke(&last, &js.undefined(), &[])).await?;
        }
        Ok(response)
    }
    pub(super) fn publish_wake_error(
        &self,
        name: J::Value,
        [started, aborted]: [bool; 2],
        error: &J::Value,
    ) -> JsResult<J, ()> {
        let js = self.team.js;
        let kind = self.policy(
            "teamPortPeerEvent",
            js.array(&[js.boolean(started), js.boolean(aborted)])?,
        )?;
        if js.nullish(&kind) {
            return Ok(());
        }
        let mut fields = vec![("type", kind.clone()), ("member", name)];
        if js.equal(&kind, &js.string("member-run-error")) {
            fields.push(("error", self.host("messageOf", from_ref(error))?));
        }
        self.publish(&fields)?;
        Ok(())
    }
}
