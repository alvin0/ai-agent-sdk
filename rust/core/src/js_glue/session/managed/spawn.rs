use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    fn admit_spawn(&self, args: &[J::Value]) -> JsResult<J, [J::Value; 3]> {
        let request = self.arg(args, 0);
        let signal = self.arg(args, 1);
        let js = self.team.js;
        let terminal = self.get("terminal")?;
        if !js.is_undefined(&js.opt_get(&terminal, "rejection")?) {
            self.reject_spawn(&terminal, request.clone())?;
        }
        self.signal()?;
        let send = self.field("surface", "sendMessage")?;
        let custom = !js.equal(&send, &self.get("sendMessage")?);
        let entry = self.method(
            "team",
            "spawnLocal",
            &[request, self.host("runStamp", &[])?, signal.clone(), js.boolean(custom)],
        )?;
        Ok([entry, send, signal])
    }
    pub(super) fn spawn(&self, args: &[J::Value]) -> JsResult<J> {
        let [entry, send, signal] = self.admit_spawn(args)?;
        let js = self.team.js;
        let worker = js.get(&entry, "worker")?;
        let id = js.get(&entry, "member")?;
        let plan = js.get(&entry, "launch")?;
        let registration = js.text(&js.get(&plan, "registration")?);
        if registration.as_deref() == Some("immediate") {
            self.attach(
                id.clone(),
                worker.clone(),
                (entry.clone(), js.get(&entry, "timeoutMs")?),
            )?;
        }
        self.timeline(&js.get(&entry, "timeline")?)?;
        let delivery = registration.as_deref() == Some("afterDelivery");
        self.task(move |s, job| async move {
            let js = s.team.js;
            let failed = if delivery {
                job.wait_result(Ok(s.deliver(entry.clone(), send, signal.clone())?))
                    .await?
            } else {
                js.undefined()
            };
            if !js.is_undefined(&failed) {
                return s.frozen(failed);
            }
            if delivery {
                s.signal()?;
                s.attach(
                    id.clone(),
                    worker.clone(),
                    (entry.clone(), js.get(&entry, "timeoutMs")?),
                )?;
            }
            let hold = js.get(&plan, "hold")?;
            if js.truthy(&hold) {
                s.mark_hold(&job, (&id, &worker), hold).await?;
            }
            let setup = if js.truthy(&js.get(&plan, "setup")?) {
                s.ensure(&[id, signal.clone()])?
            } else {
                js.undefined()
            };
            s.activate_all(&js.get(&entry, "ready")?)?;
            if !js.truthy(&setup) {
                return s.frozen(worker);
            }
            s.await_setup(&job, setup, (worker, signal)).await
        })
    }
    async fn await_setup(
        &self,
        job: &Scope<J>,
        setup: J::Value,
        (worker, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.team.js;
        let result = async {
            let prepared = job.wait_result(Ok(setup)).await?;
            self.frozen(js.get(&prepared, "worker")?)
        }
        .await;
        if result.is_err() && js.equal(&js.opt_get(&signal, "aborted")?, &js.boolean(true)) {
            let close = self.close_worker(&[js.get(&worker, "name")?, js.get(&signal, "reason")?])?;
            job.wait_result(Ok(close)).await?;
        }
        result
    }
    fn reject_spawn(&self, terminal: &J::Value, request: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let stamp = self.host("runStamp", &[])?;
        let row = js.get(terminal, "rejection")?;
        let view = self.host("rejectedSpawnView", &[row.clone(), request, self.get("opened")?, stamp])?;
        let next = self.host("copyLayers", &[row])?;
        js.set(&next, "sequence", &js.get(&view, "next")?)?;
        js.set(terminal, "rejection", &next)?;
        self.dispatch(&[js.get(&view, "event")?])
    }
    async fn mark_hold(&self, job: &Scope<J>, (id, worker): (&J::Value, &J::Value), hold: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let until = self.call("hold", from_ref(id))?;
        let done = self.bind(from_ref(id), |s, a| s.release(&s.arg(a, 0)))?;
        let pending = self.pending(id)?;
        if !js.nullish(&pending) {
            js.call(&pending, "then", &[done.clone(), done])?;
        }
        let mark = || {
            let surface = self.get("surface")?;
            // int32y run-managed-team.ts:339
            let mark = js.get(&surface, "markPending")?;
            js.invoke(&mark, &surface, &[js.get(worker, "name")?, until])
                .or_else(|e| js.member_failure(&mark, "surface.markPending", e))
        };
        if let Err(error) = mark() {
            let cause = js.caught(error)?;
            if js.truthy(&js.get(&js.get(&hold, "args")?, "0")?) {
                self.release(id)?;
            }
            let close = self.close_worker(&[js.get(worker, "name")?, cause.clone()])?;
            job.wait_result(Ok(close)).await?;
            return Err(js.throw(cause));
        }
        self.empty()
    }
}
