use super::{Js, JsResult, Live, from_ref};
impl<J: Js> Live<J> {
    pub(super) fn release(&self, id: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let done = self.method("holds", "get", from_ref(id))?;
        if !js.nullish(&done) {
            js.invoke(&done, &js.undefined(), &[])?;
        }
        self.method("holds", "delete", from_ref(id))?;
        self.empty()
    }
    pub(super) fn activate(&self, a: &[J::Value]) -> JsResult<J> {
        let id = self.arg(a, 0);
        self.release(&id)?;
        self.ready_effect(&[id])
    }
    pub(super) fn activate_all(&self, ids: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !js.nullish(ids) {
            for id in js.elements(ids)? {
                self.activate(&[id])?;
            }
        }
        self.empty()
    }
    pub(super) fn admit_port(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let worker = self.arg(a, 0);
        let id = js.get_static(&worker, "member")?;
        let timeout = js.get_static(&worker, "timeoutMs")?;
        self.attach(id, worker, (self.arg(a, 1), timeout))
    }
    pub(super) fn attach(&self, id: J::Value, worker: J::Value, (port, timeout): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.team.js;
        let pending = self.register_effect(
            id.clone(),
            js.undefined(),
            (port.clone(), timeout.clone(), js.undefined()),
        )?;
        self.store_worker(id, [worker, port, timeout, pending])
    }
    pub(super) fn rearm(&self, row: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let id = js.get_static(row, "member")?;
        let generation = js.get_static(row, "generation")?;
        let slot = self.slot(&id)?;
        if js.is_undefined(&slot) {
            return self.failure("followup");
        }
        js.set_static(&slot, "pending", &self.register(&id, &slot, generation)?)?;
        js.set_static(&self.effect_entry(&id)?, "wake", &js.get_static(row, "wake")?)?;
        self.empty()
    }
    fn register(&self, id: &J::Value, slot: &J::Value, generation: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let [port, timeout, prepared] = js.read_slots(slot, ["transport", "timeoutMs", "prepared"])?;
        let active = if js.is_undefined(&generation) {
            port
        } else {
            js.call_static(&port, "activate", from_ref(&generation))?
        };
        self.register_effect(id.clone(), generation, (active, timeout, prepared))
    }
    /// A run after an input reports to the worker observer, and a wake to the team observer.
    fn drive(&self, worker: J::Value, active: J::Value, (signal, wake): (J::Value, bool)) -> JsResult<J> {
        let observer = self.get(if wake { "reportWake" } else { "reportWorker" })?;
        let active = self.caller_transport(&worker, active)?;
        self.call("driveMember", &[worker, active, signal, observer])
    }
    /// Start the run of a worker after the host has sent what the worker needs for it.
    pub(super) fn start_run(
        &self,
        member: J::Value,
        [worker, active]: [J::Value; 2],
        (signal, wake): (J::Value, bool),
    ) -> JsResult<J> {
        if wake || !self.team.js.truthy(&self.get("hosted")?) {
            return self.drive(worker, active, (signal, wake));
        }
        self.task(move |s, job| async move {
            let sent = s.deliver_start(member, signal.clone())?;
            if !s.team.js.truthy(&job.wait_result(Ok(sent)).await?) {
                return s.empty();
            }
            job.wait_result(Ok(s.drive(worker, active, (signal, wake))?)).await
        })
    }
    fn worker_ready(&self, setup: J::Value, active: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let public = js.has(active, "launch")?;
        let hooks = !js.nullish(&self.plan("hooks")?);
        if !public && !hooks {
            return Ok(setup);
        }
        // Public admission returns before a refusal releases its slot. A model spawn
        // lets a worker enter its start hooks before the lead makes another request.
        let starts = hooks && self.has_start_hooks()?;
        let turns = match (public, starts) {
            (true, true) => 14.,
            (true, false) => 6.,
            (false, true) => 0.,
            (false, false) => 36.,
        };
        self.host("workerReady", &[setup, js.number(turns)])
    }
    fn has_start_hooks(&self) -> JsResult<J, bool> {
        let js = self.team.js;
        let options = self.get("options")?;
        let worker = js.get_static(&options, "workerSessionOptions")?;
        for scope in [options, worker] {
            let hooks = js.opt_get_static(&scope, "lifecycleHooks")?;
            if !js.nullish(&hooks) && self.has_start_hook(&hooks)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn has_start_hook(&self, hooks: &J::Value) -> JsResult<J, bool> {
        let js = self.team.js;
        let sources = if js.is_array(hooks)? {
            js.elements(hooks)?
        } else {
            vec![hooks.clone()]
        };
        for source in sources {
            if js.has(&source, "SessionStart")? || js.has(&source, "SubagentStart")? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn start_worker(
        &self,
        member: J::Value,
        active: J::Value,
        (timeout, parent, wake): (J::Value, J::Value, bool),
    ) -> JsResult<J> {
        self.task(move |s, mut job| async move {
            job.channel = s.team.completions.clone();
            let setup = s.ensure(from_ref(&member))?;
            // Leave the caller time to enqueue mail or receive the spawn tool result.
            let ready = s.worker_ready(setup, &active)?;
            let worker = job.wait_result(Ok(ready)).await?;
            if s.team.js.truthy(&s.team.js.get_static(&parent, "aborted")?) {
                return s.empty();
            }
            let (signal, scope) = s.call_scope(parent, timeout)?;
            let result = async {
                let run = s.start_run(member, [worker, active], (signal, wake))?;
                job.wait_result(Ok(run)).await
            }
            .await;
            s.end_scope(scope)?;
            result
        })
    }
    pub(super) fn ensure(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(a, 0);
        let slot = self.slot(&member)?;
        let parent = self.effect_scope(from_ref(&member))?;
        if js.is_undefined(&slot) || js.is_undefined(&parent) {
            return self.failure("setup");
        }
        let current = js.get_static(&slot, "setup")?;
        if !js.nullish(&current) {
            return Ok(current);
        }
        let scope = self.host("workerAdmissionScope", &[parent, self.arg(a, 1)])?;
        let target = slot.clone();
        let setup = self.task(move |s, mut job| async move {
            job.channel = s.team.completions.clone();
            let result = async {
                let loading = s.setup_worker(
                    member,
                    js.get_static(&scope, "signal")?,
                    js.get_static(&target, "timeoutMs")?,
                )?;
                let prepared = job.wait_result(Ok(loading)).await?;
                js.set_static(&target, "prepared", &prepared)?;
                js.set_static(&target, "worker", &js.get_static(&prepared, "worker")?)?;
                Ok(prepared)
            }
            .await;
            js.call_static(&scope, "dispose", &[])?;
            result
        })?;
        js.set_static(&slot, "setup", &setup)?;
        Ok(setup)
    }
}
