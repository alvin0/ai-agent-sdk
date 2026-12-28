use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    fn admit_spawn(&self, args: &[J::Value]) -> JsResult<J, [J::Value; 2]> {
        let request = self.arg(args, 0);
        let signal = self.arg(args, 1);
        let js = self.team.js;
        let terminal = self.get("terminal")?;
        if !js.is_undefined(&js.opt_get_static(&terminal, "rejection")?) {
            self.reject_spawn(&terminal, request.clone())?;
        }
        self.signal()?;
        let entry = self.method(
            "team",
            "spawnLocal",
            &[
                request,
                self.host("runStamp", &[])?,
                signal.clone(),
                self.get("hostSends")?,
                self.lead_run()?,
            ],
        )?;
        Ok([entry, signal])
    }
    pub(super) fn spawn(&self, args: &[J::Value]) -> JsResult<J> {
        let [entry, signal] = self.admit_spawn(args)?;
        let js = self.team.js;
        let [worker, id, plan] = js.read_slots(&entry, ["worker", "member", "launch"])?;
        self.attach(
            id.clone(),
            worker.clone(),
            (entry.clone(), js.get_static(&entry, "timeoutMs")?),
        )?;
        self.timeline(&js.get_static(&entry, "timeline")?)?;
        self.wakes(&entry)?;
        self.task(move |s, mut job| async move {
            let js = s.team.js;
            let hold = js.get_static(&plan, "hold")?;
            let setup = if js.truthy(&js.get_static(&plan, "setup")?) {
                s.ensure(&[id.clone(), signal.clone()])?
            } else {
                js.undefined()
            };
            s.activate_all(&js.get_static(&entry, "ready")?)?;
            drop((plan, entry));
            let joined = if js.truthy(&setup) {
                job.channel = s.team.completions.clone();
                let joined = s.await_setup(&job, setup, (&id, signal)).await?;
                job.channel = None;
                joined
            } else {
                s.frozen(worker.clone())?
            };
            if js.truthy(&hold) {
                s.mark_hold(&job, (&id, &worker), hold).await?;
            }
            Ok(joined)
        })
    }
    async fn await_setup(&self, job: &Scope<J>, setup: J::Value, (id, signal): (&J::Value, J::Value)) -> JsResult<J> {
        let js = self.team.js;
        let result = async {
            let prepared = job.wait_result(Ok(setup)).await?;
            self.frozen(js.get_static(&prepared, "worker")?)
        }
        .await;
        if result.is_err() {
            self.signal()?;
        }
        // A worker that got no task has left the team already.
        if result.is_err() && self.aborted(&signal)? && !js.is_undefined(&self.slot(id)?) {
            // The worker is not in the team yet, so only its id can address it.
            let close = self.start_close(id.clone(), js.undefined(), js.get_static(&signal, "reason")?)?;
            job.wait_result(Ok(self.closed_in_time(close)?)).await?;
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
        let name = js.get_static(worker, "name")?;
        let status = js.get_static(&js.get_static(&self.lookup(&name)?, "worker")?, "status")?;
        if !js.equal(&status, &js.string("pending")) {
            // The setup took longer than the workers that this one waits for.
            return self.empty();
        }
        let until = self.hold(id)?;
        let done = self.bind(from_ref(id), |s, a| s.release(&s.arg(a, 0)))?;
        let pending = self.pending(id)?;
        if !js.nullish(&pending) {
            js.call_static(&pending, "then", &[done.clone(), done])?;
        }
        let mark = || {
            let surface = self.get("surface")?;
            // int32y run-managed-team.ts:339
            let mark = js.get_static(&surface, "markPending")?;
            js.invoke(&mark, &surface, &[name.clone(), until])
                .or_else(|e| js.member_failure(&mark, "surface.markPending", e))
        };
        if let Err(error) = mark() {
            let cause = js.caught(error)?;
            if js.truthy(&js.get_static(&js.get_static(&hold, "args")?, "0")?) {
                self.release(id)?;
            }
            let close = self.close_worker(&[name, cause.clone()])?;
            job.wait_result(Ok(close)).await?;
            return Err(js.throw(cause));
        }
        self.empty()
    }
}
