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
    pub(super) fn drive(&self, worker: J::Value, active: J::Value, (signal, wake): (J::Value, bool)) -> JsResult<J> {
        let observer = self.get(if wake { "reportWake" } else { "reportWorker" })?;
        self.call("driveMember", &[worker, active, signal, observer])
    }
    pub(super) fn start_worker(
        &self,
        member: J::Value,
        active: J::Value,
        (timeout, parent, wake): (J::Value, J::Value, bool),
    ) -> JsResult<J> {
        self.task(move |s, mut job| async move {
            job.channel = s.team.completions.clone();
            let worker = job.wait_result(Ok(s.ensure(&[member])?)).await?;
            let scope = s.host("workerCallScope", &[parent, timeout])?;
            let result = async {
                let signal = s.team.js.get_static(&scope, "signal")?;
                job.wait_result(Ok(s.drive(worker, active, (signal, wake))?)).await
            }
            .await;
            s.team.js.call_static(&scope, "dispose", &[])?;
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
