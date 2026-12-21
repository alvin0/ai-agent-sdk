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
        self.method("effects", "ready", &[id])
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
        let id = js.get(&worker, "member")?;
        let timeout = js.get(&worker, "timeoutMs")?;
        self.attach(id, worker, (self.arg(a, 1), timeout))
    }
    pub(super) fn attach(&self, id: J::Value, worker: J::Value, (port, timeout): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.team.js;
        let slot = js.record(&[("worker", worker), ("transport", port), ("timeoutMs", timeout)])?;
        js.set(&slot, "pending", &self.register(&id, &slot, js.undefined())?)?;
        self.method("capabilities", "set", &[id, slot])?;
        self.empty()
    }
    pub(super) fn rearm(&self, row: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let id = js.get(row, "member")?;
        let generation = js.get(row, "generation")?;
        let slot = self.slot(&id)?;
        if js.is_undefined(&slot) {
            return self.failure("followup");
        }
        js.set(&slot, "pending", &self.register(&id, &slot, generation)?)?;
        self.empty()
    }
    fn register(&self, id: &J::Value, slot: &J::Value, generation: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let port = js.get(slot, "transport")?;
        let timeout = js.get(slot, "timeoutMs")?;
        let prepared = js.get(slot, "prepared")?;
        let active = if js.is_undefined(&generation) {
            port
        } else {
            js.call(&port, "activate", from_ref(&generation))?
        };
        let (start, limit) = if js.truthy(&prepared) {
            (
                self.bind(&[prepared, active], |s, a| {
                    s.drive(s.arg(a, 0), s.arg(a, 1), s.arg(a, 2))
                })?,
                timeout,
            )
        } else {
            (
                self.bind(&[id.clone(), active, timeout], Self::start_worker)?,
                js.undefined(),
            )
        };
        self.method("effects", "register", &[id.clone(), start, limit, generation])
    }
    fn drive(&self, worker: J::Value, active: J::Value, signal: J::Value) -> JsResult<J> {
        self.host(
            "driveManagedMember",
            &[
                self.get("lead")?,
                worker,
                active,
                signal,
                self.field("admission", "observation")?,
                self.field("grants", "sessionTools")?,
                self.get("reportWorker")?,
            ],
        )
    }
    fn start_worker(&self, a: &[J::Value]) -> JsResult<J> {
        let member = self.arg(a, 0);
        let active = self.arg(a, 1);
        let timeout = self.arg(a, 2);
        let parent = self.arg(a, 3);
        self.task(move |s, job| async move {
            let worker = job.wait_result(Ok(s.ensure(&[member])?)).await?;
            let scope = s.host("workerCallScope", &[parent, timeout])?;
            let result = async {
                let signal = s.team.js.get(&scope, "signal")?;
                job.wait_result(Ok(s.drive(worker, active, signal)?)).await
            }
            .await;
            s.team.js.call(&scope, "dispose", &[])?;
            result
        })
    }
    pub(super) fn ensure(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(a, 0);
        let slot = self.slot(&member)?;
        let parent = self.method("effects", "scope", from_ref(&member))?;
        if js.is_undefined(&slot) || js.is_undefined(&parent) {
            return self.failure("setup");
        }
        let current = js.get(&slot, "setup")?;
        if !js.nullish(&current) {
            return Ok(current);
        }
        let scope = self.host("workerAdmissionScope", &[parent, self.arg(a, 1)])?;
        let target = slot.clone();
        let setup = self.task(move |s, job| async move {
            let result = async {
                let loading = s.setup_worker(member, js.get(&scope, "signal")?, js.get(&target, "timeoutMs")?)?;
                let prepared = job.wait_result(Ok(loading)).await?;
                js.set(&target, "prepared", &prepared)?;
                js.set(&target, "worker", &js.get(&prepared, "worker")?)?;
                Ok(prepared)
            }
            .await;
            js.call(&scope, "dispose", &[])?;
            result
        })?;
        js.set(&slot, "setup", &setup)?;
        Ok(setup)
    }
}
