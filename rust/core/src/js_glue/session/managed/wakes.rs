//! Runs that the team starts itself. They report to the observer of the team,
//! and the team events show where such a run starts and how it ends.
use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::agent::response_failure;
use crate::team::coordination::{self, WakeOutcome};

impl<J: Js> Live<J> {
    /// Start the idle lead for a message. An input that comes right after the message
    /// starts the run instead, and that run reads the message too.
    /// The engine asks for a wake after a run of the lead has settled. The host may still have to
    /// close that run, so such a wake waits for it. Any other caller reaches the run that goes on.
    pub(super) fn wake_lead(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let settled = js.truthy(&self.arg(a, 0));
        let busy = || {
            if settled {
                self.aborted(&self.stopped()?)
            } else {
                self.lead_unavailable()
            }
        };
        if js.truthy(&self.get("waking")?) || busy()? {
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
            // An earlier run of the lead can have read the input already.
            if !crate::run_engine::resident::lead_wake_ready(
                js.truthy(&s.method("lead", "hasUnansweredInput", &[])?),
                || Ok(js.truthy(&s.get("leadCancelled")?)),
                || s.lead_unavailable(),
            )? {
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
        Ok(self.lead_runs()? || self.aborted(&self.stopped()?)?)
    }
    /// Cancel the lead, and wait until a run that the team started has ended.
    pub(super) fn cancel_lead(&self, reason: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.team.js;
        self.put("leadCancelled", js.boolean(true))?;
        let cancelled = if self.lead_runs()? {
            Some(self.host("cancelOwnedSession", &[self.get("lead")?, reason])?)
        } else {
            None
        };
        // Without a run of the team there is no end to wait for.
        if js.is_undefined(&self.get("leadWake")?) && !js.truthy(&self.get("waking")?) {
            return Ok(cancelled);
        }
        let cancelled = self.all("allSettled", js.array(cancelled.as_slice())?)?;
        let ended = self.task(move |s, job| async move {
            job.wait_result(Ok(cancelled)).await?;
            // A listener of the start cancels the run before its promise exists.
            job.wait_result(s.last_wake()).await
        })?;
        Ok(Some(ended))
    }
    /// The end of the last run that the team started for the lead, with or without an error.
    fn last_wake(&self) -> JsResult<J> {
        self.all("allSettled", self.team.js.array(&[self.get("leadWake")?])?)
    }
    fn start_wake(&self, name: &J::Value, options: J::Value) -> JsResult<J> {
        self.wake_started(name)?;
        coordination::wake_admission(self.team.js.truthy(&self.get("leadCancelled")?))
            .map_err(|message| self.team.js.error("Error", message))?;
        self.method("lead", "runPending", &[options])
    }
    /// Let the lead answer what reached it between two inputs. The result is undefined
    /// when the team itself stopped the run.
    pub(super) fn wake_run(&self, a: &[J::Value]) -> JsResult<J> {
        let given = self.arg(a, 0);
        let limit = self.method("effects", "leadWakeLimit", &[])?;
        let (signal, scope) = self.call_scope(given.clone(), limit)?;
        self.put("leadCancelled", self.team.js.boolean(false))?;
        let name = self.get("leadName")?;
        let options = self.call("wakeInvocation", &[name.clone(), signal.clone()])?;
        // An observer of the start can give the lead more input. This run reads it too.
        self.put("waking", self.team.js.boolean(true))?;
        let pending = self.start_wake(&name, options);
        self.put("runningWake", self.team.js.boolean(true))?;
        self.put("waking", self.team.js.boolean(false))?;
        let run = self.task(move |s, job| async move {
            let result = job.wait_result(pending).await;
            s.put("runningWake", s.team.js.boolean(false))?;
            let caller = s.aborted(&given)? || s.aborted(&s.stopped()?)?;
            let outcome = WakeOutcome::resolve(
                caller,
                || Ok(s.aborted(&signal)? || s.team.js.truthy(&s.get("leadCancelled")?)),
                result.is_err(),
                || s.lead_runs(),
            )?;
            if outcome == WakeOutcome::WaitForLead {
                // An observer of the start gave the lead a run of its own, and that run reads the input.
                s.call("endWake", &[name])?;
                s.end_scope(scope)?;
                job.wait_result(s.method("lead", "whenIdle", &[given])).await?;
                return s.empty();
            }
            let ended = s.wake_ended(&job, (name, outcome.cancelled()), result).await;
            s.end_scope(scope)?;
            match outcome {
                WakeOutcome::Interrupted => ended,
                WakeOutcome::Suppressed | WakeOutcome::WaitForLead => s.empty(),
                WakeOutcome::Synthesize => s.synthesized(ended),
            }
        })?;
        self.put("leadWake", run.clone())?;
        Ok(run)
    }
    /// An error, or an answer that the engine did not accept, fails the synthesis of the lead.
    fn synthesized(&self, ended: JsResult<J>) -> JsResult<J> {
        let js = self.team.js;
        let error = match ended {
            Ok(response) => {
                let failure = response_failure(js, &response)?;
                if js.is_undefined(&failure) {
                    return Ok(response);
                }
                js.new_instance("Error", &[failure])?
            }
            Err(error) => js.caught(error)?,
        };
        self.method("synthesis", "failWake", &[self.host("messageOf", from_ref(&error))?])?;
        Err(js.throw(error))
    }
    /// The deadline of a wake is the one of the team, not the one of a worker.
    pub(super) fn wake_limit(&self) -> JsResult<J> {
        self.get("wakeLimit")
    }
    pub(super) fn wake_scope(&self, parent: J::Value) -> JsResult<J, (J::Value, Option<J::Value>)> {
        self.call_scope(parent, self.wake_limit()?)
    }
    pub(super) fn call_scope(&self, parent: J::Value, limit: J::Value) -> JsResult<J, (J::Value, Option<J::Value>)> {
        let js = self.team.js;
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
        self.call("publish", &[js.record_static(fields)?])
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
        let failed = !js.is_undefined(&failure);
        let kind = coordination::terminal_event(true, false, failed).unwrap_or_default();
        let mut fields = vec![("type", js.string(kind)), ("member", name)];
        if failed {
            fields.push(("error", failure));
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

impl<J: Js> Live<J> {
    /// An idle member can have an application-owned task ahead of the incoming mail.
    pub(super) fn begin_worker_wake(&self, a: &[J::Value]) -> JsResult<J> {
        let id = self.arg(a, 0);
        let signal = self.arg(a, 1);
        self.task(move |s, job| async move {
            let name = s.name_of(&id)?;
            let hold = s.external_pending(&name)?;
            if !s.team.js.is_undefined(&hold) {
                job.wait_result(Ok(s.wait(hold, signal)?)).await?;
            }
            s.wake_started(&name)?;
            s.empty()
        })
    }

    /// Linked and local members report through the same observer.
    pub(super) fn end_worker_wake(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.name_of(&self.arg(a, 0))?;
        let aborted = self.aborted(&self.arg(a, 1))?;
        let failed = self.team.js.truthy(&self.arg(a, 2));
        let value = self.arg(a, 3);
        self.task(move |s, job| async move {
            let result = if failed { Err(s.team.js.throw(value)) } else { Ok(value) };
            s.wake_ended(&job, (name, aborted), result).await
        })
    }
}
