use super::{Js, JsResult, Live, from_ref};
use crate::run_engine::team_decisions::{host_wait, member_wake};
use crate::team::coordination::leases::{Detach, Join, Pending, Quiet, Route, Work};
use crate::team::host_ports::routing::WorkerRead;

impl<J: Js> Live<J> {
    pub(super) fn wait(&self, pending: J::Value, signal: J::Value) -> JsResult<J> {
        self.wait_effect(pending, self.team.js.record_static(&[("signal", signal)])?)
    }
    pub(super) fn all(&self, method: &str, items: J::Value) -> JsResult<J> {
        let js = self.team.js;
        js.call(&js.global_value("Promise")?, method, &[items])
    }
    pub(super) fn route(&self, name: &J::Value) -> JsResult<J, Route> {
        let lead = self.lead(name)?;
        let hosted = self.team.js.truthy(&self.method("linked", "has", from_ref(name))?);
        Ok(Route::resolve(lead, hosted))
    }
    pub(super) fn wait_effect(&self, pending: J::Value, options: J::Value) -> JsResult<J> {
        self.host("waitEffect", &[pending, options])
    }
    pub(super) fn idle(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.arg(a, 0);
        let signal = self.arg(a, 1);
        self.task(move |s, job| s.do_idle(job, name, signal))
    }
    async fn do_idle(self, job: super::Scope<J>, name: J::Value, signal: J::Value) -> JsResult<J> {
        self.check(&signal)?;
        let pending = self.external_pending(&name)?;
        if !self.team.js.is_undefined(&pending) {
            job.wait_result(Ok(self.wait(pending, signal.clone())?)).await?;
        }
        match self.route(&name)? {
            Route::Lead => {
                job.wait_result(Ok(self.method("lead", "whenIdle", &[signal])?)).await?;
                self.empty()
            }
            Route::Hosted => self.method("linked", "whenIdle", &[name, signal]),
            Route::Worker => self.wait_member(job, name, signal).await,
        }
    }
    async fn wait_member(self, job: super::Scope<J>, name: J::Value, signal: J::Value) -> JsResult<J> {
        let member = self.local_id(&name, "member")?;
        loop {
            let current = self.pending(&member)?;
            let wait = self.wait(current.clone(), signal.clone())?;
            job.wait_result(Ok(wait)).await?;
            if self.team.js.equal(&current, &self.pending(&member)?) {
                return self.empty();
            }
        }
    }
    pub(super) fn members_idle(&self, a: &[J::Value]) -> JsResult<J> {
        let signal = self.arg(a, 0);
        self.task(move |s, job| s.do_members_idle(job, signal))
    }
    async fn do_members_idle(self, job: super::Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        self.check(&signal)?;
        loop {
            let list = self.all_pending()?;
            let wait = self.wait(self.all("allSettled", js.array(&list)?)?, signal.clone())?;
            job.wait_result(Ok(wait)).await?;
            if !self.has_new_work(&list)? {
                return self.empty();
            }
        }
    }
    pub(super) fn await_worker(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.arg(a, 0);
        let options = self.arg(a, 1);
        self.task(move |s, job| s.do_await_worker(job, name, options))
    }
    async fn do_await_worker(self, mut job: super::Scope<J>, name: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let wait = self.host("copyLayers", &[options])?;
        let view = self.lookup(&name)?;
        let id = js.get_static(&view, "member")?;
        let worker = js.get_static(&view, "worker")?;
        let lease = js.get_static(&view, "lease")?;
        let pending = self.pending(&id)?;
        match WorkerRead::plan(
            js.equal(&lease, &js.string("snapshot")),
            || -> JsResult<J, ()> {
                let signal = js.opt_get_static(&wait, "signal")?;
                if !js.nullish(&signal) {
                    js.call_labeled(&signal, ("throwIfAborted", "wait?.signal?.throwIfAborted"), &[])?;
                }
                self.host("waitDeadline", std::slice::from_ref(&wait))?;
                Ok(())
            },
            || {
                let value = js.get_static(&worker, "result")?;
                (!js.is_undefined(&value))
                    .then(|| js.get_static(&worker, "result"))
                    .transpose()
            },
        )? {
            WorkerRead::Snapshot(None) => return self.empty(),
            WorkerRead::Snapshot(Some(result)) => return self.frozen(result),
            WorkerRead::Await => (),
        }
        drop((view, worker, lease, name));
        job.channel = self.team.completions.clone();
        job.wait_result(Ok(self.wait_effect(pending, wait.clone())?)).await?;
        let closing = js.opt_get_static(&self.method("closing", "get", from_ref(&id))?, "cancellation")?;
        if !js.is_undefined(&closing) {
            job.wait_result(Ok(self.wait_effect(closing, wait)?)).await?;
        }
        if self.terminal()? {
            return self.empty();
        }
        self.host("workerResult", &[self.method("team", "readResult", &[id])?])
    }
    pub(super) fn quiet(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let signal = self.arg(a, 0);
        let dispose = self.get("disposeTask")?;
        let join = Join {
            detached: js.truthy(&self.get("detachedLead")?),
            closing: !js.is_undefined(&dispose),
            custom: js.truthy(&self.get("customIdle")?),
            work: Work {
                delivering: js.truthy(&self.field("deliveries", "size")?),
                ..Work::default()
            },
        };
        match join.next() {
            Quiet::Detached => self.policy(
                "teamPortFacadeError",
                js.array(&[js.string("member"), self.get("leadName")?])?,
            ),
            Quiet::Closing => self.wait(dispose, signal),
            Quiet::Public => self.public_idle(signal),
            Quiet::Drain => {
                let mail = self.wait(self.all("allSettled", self.get("deliveries")?)?, signal.clone())?;
                let begin = self.bind(&[signal], |s, a| s.method("synthesis", "whenQuiet", &[s.arg(a, 0)]))?;
                js.call_static(&mail, "then", &[begin])
            }
            Quiet::Synthesize => self.method("synthesis", "whenQuiet", &[signal]),
        }
    }
    pub(super) fn local_id(&self, name: &J::Value, error: &str) -> JsResult<J> {
        let js = self.team.js;
        let worker = self.method("team", "memberAt", from_ref(name))?;
        if js.nullish(&worker) {
            return self.policy("teamPortFacadeError", js.array(&[js.string(error), name.clone()])?);
        }
        js.get_static(&worker, "member")
    }
    pub(super) fn mark(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(a, 0);
        let until = self.arg(a, 1);
        match self.route(&name)?.pending(
            js.is_undefined(&until),
            || self.local_id(&name, "attached"),
            |id| Ok(js.truthy(&self.method("holds", "has", from_ref(id))?)),
        )? {
            Pending::Release(id) => {
                self.method("effects", "release", &[id])?;
            }
            Pending::KeepSetup => return self.empty(),
            Pending::Replace => {}
        }
        self.set_pending(name, until)?;
        self.empty()
    }
    /// Input of the user ends a wait of this member early.
    pub(super) fn notify_steer(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.arg(a, 0);
        match self.route(&name)? {
            Route::Lead => {
                self.method("team", "interruptWait", &[])?;
                self.call("steer", &[])?;
            }
            Route::Hosted => {}
            Route::Worker => {
                self.method("team", "interruptWait", &[self.member(&name)?])?;
            }
        }
        self.empty()
    }
    pub(super) fn wake(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(a, 0);
        if self.lead(&name)? {
            let input = js.record_static(&[("reason", self.arg(a, 1))])?;
            self.announce("wake", input)?;
            return self.wake_lead(&[]);
        }
        let member = self.local_id(&name, "attached")?;
        let held = js.truthy(&self.method("holds", "has", from_ref(&member))?);
        let registered = js.truthy(&self.method("capabilities", "has", from_ref(&member))?);
        if member_wake([held, registered]) == "closed" {
            return self.failure("closed");
        }
        let input = js.record_static(&[("reason", self.arg(a, 1)), ("member", member)])?;
        let update = self.announce("wake", input)?;
        self.method("effects", "wake", from_ref(&update))?;
        self.method("effects", "activateAll", &[js.get_static(&update, "ready")?])
    }
    pub(super) fn ticket(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.signal()?;
        let value = self.host("beginHostWait", &[self.get("engine")?, self.arg(a, 0), self.arg(a, 1)])?;
        if js.equal(&value, &js.null()) {
            let error = js.construct(
                &js.get_static(&self.team.host, "AgentSdkError")?,
                &[self.field("labels", "cycle")?, self.field("labels", "cycleCode")?],
            )?;
            return Err(js.throw(error));
        }
        self.bind(&[js.record_static(&[("ticket", value)])?], |s, a| {
            let js = s.team.js;
            let handle = s.arg(a, 0);
            let ticket = js.get_static(&handle, "ticket")?;
            if host_wait([!js.equal(&ticket, &js.null()), s.terminal()?]) == "finish" {
                s.method("engine", "finishHostWait", &[ticket])?;
            }
            js.set_static(&handle, "ticket", &js.null())?;
            s.empty()
        })
    }
    pub(super) fn record(&self, a: &[J::Value]) -> JsResult<J> {
        self.signal()?;
        self.method(
            "team",
            "recordMemberOutcome",
            &[self.arg(a, 0), self.arg(a, 1), self.arg(a, 2)],
        )?;
        self.empty()
    }
    pub(super) fn detach(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(a, 0);
        let plan = Detach::plan(
            self.lead(&name)?,
            self.terminal()?,
            || -> JsResult<J, _> { Ok(js.truthy(&self.method("linked", "detach", from_ref(&name))?)) },
            || {
                let worker = self.method("team", "workerAt", from_ref(&name))?;
                Ok((!js.nullish(&worker)).then_some(worker))
            },
        )?;
        match plan {
            Detach::Reuse => {
                self.team
                    .map("reusable", "set", &[self.get("surface")?, self.get("delivery")?])?;
            }
            Detach::DetachLead => self.put("detachedLead", js.boolean(true))?,
            Detach::Unlinked => {}
            Detach::NotAttached => {
                self.policy("teamPortFacadeError", js.array(&[js.string("attached"), name])?)?;
            }
            Detach::Transfer(worker) => {
                let id = js.get_static(&worker, "member")?;
                self.method("team", "transferWorker", from_ref(&id))?;
            }
        }
        self.empty()
    }
    pub(super) fn instructions(&self, a: &[J::Value]) -> JsResult<J> {
        let name = self.arg(a, 0);
        self.signal()?;
        self.method("engine", "peerInstructions", &[name])
    }
}
