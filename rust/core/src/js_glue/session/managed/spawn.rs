use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    fn admit_spawn(&self, args: &[J::Value]) -> JsResult<J, [J::Value; 3]> {
        let request = self.arg(args, 0);
        let signal = self.arg(args, 1);
        let js = self.team.js;
        let terminal = self.get("terminal")?;
        if !js.is_undefined(&js.opt_get_static(&terminal, "rejection")?) {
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
        let [worker, id, plan] = js.read_slots(&entry, ["worker", "member", "launch"])?;
        let registration = js.text(&js.get_static(&plan, "registration")?);
        if registration.as_deref() == Some("immediate") {
            self.attach(
                id.clone(),
                worker.clone(),
                (entry.clone(), js.get_static(&entry, "timeoutMs")?),
            )?;
        }
        self.timeline(&js.get_static(&entry, "timeline")?)?;
        let delivery = registration.as_deref() == Some("afterDelivery");
        self.task(move |s, mut job| async move {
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
                    (entry.clone(), js.get_static(&entry, "timeoutMs")?),
                )?;
            }
            let hold = js.get_static(&plan, "hold")?;
            if js.truthy(&hold) {
                s.mark_hold(&job, (&id, &worker), hold).await?;
            }
            let setup = if js.truthy(&js.get_static(&plan, "setup")?) {
                s.ensure(&[id, signal.clone()])?
            } else {
                js.undefined()
            };
            s.activate_all(&js.get_static(&entry, "ready")?)?;
            drop((plan, entry));
            if !js.truthy(&setup) {
                return s.frozen(worker);
            }
            job.channel = s.team.completions.clone();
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
            self.frozen(js.get_static(&prepared, "worker")?)
        }
        .await;
        if result.is_err() && js.equal(&js.opt_get_static(&signal, "aborted")?, &js.boolean(true)) {
            let close = self.close_worker(&[js.get_static(&worker, "name")?, js.get_static(&signal, "reason")?])?;
            job.wait_result(Ok(close)).await?;
        }
        result
    }
    fn reject_spawn(&self, terminal: &J::Value, request: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let stamp = self.host("runStamp", &[])?;
        let row = js.get_static(terminal, "rejection")?;
        let view = self.host("rejectedSpawnView", &[row.clone(), request, self.get("opened")?, stamp])?;
        let next = self.host("copyLayers", &[row])?;
        js.set_static(&next, "sequence", &js.get_static(&view, "next")?)?;
        js.set_static(terminal, "rejection", &next)?;
        self.dispatch(&[js.get_static(&view, "event")?])
    }
    async fn mark_hold(&self, job: &Scope<J>, (id, worker): (&J::Value, &J::Value), hold: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let until = self.call("hold", from_ref(id))?;
        let done = self.bind(from_ref(id), |s, a| s.release(&s.arg(a, 0)))?;
        let pending = self.pending(id)?;
        if !js.nullish(&pending) {
            js.call_static(&pending, "then", &[done.clone(), done])?;
        }
        let mark = || {
            let surface = self.get("surface")?;
            // int32y run-managed-team.ts:339
            let mark = js.get_static(&surface, "markPending")?;
            js.invoke(&mark, &surface, &[js.get_static(worker, "name")?, until])
                .or_else(|e| js.member_failure(&mark, "surface.markPending", e))
        };
        if let Err(error) = mark() {
            let cause = js.caught(error)?;
            if js.truthy(&js.get_static(&js.get(&hold, "args")?, "0")?) {
                self.release(id)?;
            }
            let close = self.close_worker(&[js.get_static(worker, "name")?, cause.clone()])?;
            job.wait_result(Ok(close)).await?;
            return Err(js.throw(cause));
        }
        self.empty()
    }
}
