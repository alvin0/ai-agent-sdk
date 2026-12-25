use super::{Js, JsResult, Live, Scope, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn effect_entry(&self, id: &J::Value) -> JsResult<J> {
        self.method("memberEntries", "get", from_ref(id))
    }
    pub(super) fn effect_scope(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let entry = self.effect_entry(&self.arg(args, 0))?;
        if js.is_undefined(&entry) {
            return self.empty();
        }
        js.get_static(&js.get_static(&entry, "cancellation")?, "signal")
    }
    pub(super) fn register_effect(
        &self,
        id: J::Value,
        mut generation: J::Value,
        (port, timeout, prepared): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.team.js;
        if js.is_undefined(&generation) {
            generation = js.get_static(&self.host("queueBindings", &[])?, "firstGeneration")?;
        }
        let previous = self.effect_entry(&id)?;
        if js.truthy(&previous) {
            self.policy(
                "teamPortLease",
                js.record_static(&[
                    ("operation", js.string("register")),
                    ("previous", js.get_static(&previous, "generation")?),
                    ("generation", generation.clone()),
                ])?,
            )?;
        }
        let entry = self.host("memberEntry", &[generation, previous, port, timeout, prepared])?;
        self.method("memberEntries", "set", &[id, entry.clone()])?;
        self.response_promise(&entry)
    }
    fn response_promise(&self, entry: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        js.get_static(&js.get_static(entry, "response")?, "promise")
    }
    pub(super) fn ready_effect(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let id = self.arg(a, 0);
        let entry = self.effect_entry(&id)?;
        let port = js.opt_get_static(&entry, "execute")?;
        if !js.truthy(&port) {
            return self.policy(
                "teamPortLease",
                js.record_static(&[
                    ("operation", js.string("ready")),
                    ("attached", js.boolean(!js.is_undefined(&entry))),
                    ("started", js.boolean(true)),
                ])?,
            );
        }
        js.set_static(&entry, "execute", &js.undefined())?;
        self.task(move |s, mut job| {
            job.channel = s.team.completions.clone();
            s.launch_effect(job, id, (entry, port))
        })?;
        self.empty()
    }
    fn forget_effect(&self, id: &J::Value, entry: &J::Value) -> JsResult<J> {
        if self.team.js.equal(&self.effect_entry(id)?, entry) {
            self.method("memberEntries", "delete", from_ref(id))?;
        }
        self.empty()
    }
    async fn launch_effect(self, job: Scope<J>, id: J::Value, (entry, port): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.team.js;
        let [response, cancel, prior] = js.read_slots(&entry, ["response", "cancellation", "previous"])?;
        if !js.is_undefined(&prior) {
            if let Ok(p) = self.response_promise(&prior) {
                let _ = job.wait_result(Ok(p)).await;
            }
            js.set_static(&entry, "previous", &js.undefined())?;
        }
        drop(prior);
        let mut scope = None;
        let result = async {
            let aborted = || js.get_static(&js.get_static(&cancel, "signal")?, "aborted");
            if js.truthy(&aborted()?) && !js.truthy(&self.policy("teamPortLaunch", aborted()?)?) {
                return js.call_static(&response, "resolve", &[js.undefined()]);
            }
            let [mut timeout, prepared, wake] = js.read_slots(&entry, ["timeoutMs", "prepared", "wake"])?;
            let wake = js.truthy(&wake);
            if wake {
                timeout = self.wake_limit()?;
            }
            let ready = js.truthy(&prepared);
            let limit = if ready { timeout.clone() } else { js.undefined() };
            let active = self.host("memberCallScope", &[cancel, limit])?;
            scope = Some(active.clone());
            let resolve = js.get_static(&response, "resolve")?;
            let signal = js.get_static(&active, "signal")?;
            if wake {
                self.wake_started(&self.name_of(&id)?)?;
            }
            let pending = if ready {
                self.drive(prepared, port, (signal.clone(), wake))
            } else {
                self.start_worker(id.clone(), port, (timeout, signal.clone(), wake))
            };
            let result = job.wait_result(pending).await;
            if wake {
                let member = (self.name_of(&id)?, self.aborted(&signal)?);
                self.wake_ended(&job, member, result).await?;
            } else {
                result?;
            }
            js.invoke(&resolve, &response, &[js.undefined()])
        }
        .await;
        let settled = result.or_else(|e| js.call_static(&response, "reject", &[js.caught(e)?]));
        if let Some(scope) = scope {
            js.call_static(&scope, "dispose", &[])?;
        }
        self.forget_effect(&id, &entry)?;
        settled
    }
    pub(super) fn cancel_effect(&self, args: &[J::Value]) -> JsResult<J> {
        let id = self.arg(args, 0);
        let reason = self.arg(args, 1);
        self.task(move |s, job| s.drain_effects(job, id, reason))
    }
    async fn drain_effects(self, job: Scope<J>, id: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let mut current = self.effect_entry(&id)?;
        if js.is_undefined(&current) {
            return self.empty();
        }
        let mut chain = Vec::new();
        let mut started = Vec::new();
        while !js.is_undefined(&current) {
            started.push(js.boolean(js.is_undefined(&js.get_static(&current, "execute")?)));
            let previous = js.get_static(&current, "previous")?;
            chain.push(current);
            current = previous;
        }
        let release = self.policy("teamPortCancel", js.array(&started)?)?;
        for entry in &chain {
            js.call_static(&js.get_static(entry, "cancellation")?, "abort", from_ref(&reason))?;
        }
        for index in js.elements(&release)? {
            let Some(entry) = chain.get(crate::js_glue::executor_codec::effect_id(js, &index)? as usize) else {
                return Err(js.error("TypeError", "Invalid cancellation index"));
            };
            js.call_static(&js.get_static(entry, "response")?, "resolve", &[js.undefined()])?;
            self.forget_effect(&id, entry)?;
        }
        let pending = chain
            .iter()
            .map(|e| self.response_promise(e))
            .collect::<Result<Vec<_>, _>>()?;
        job.wait_result(Ok(self.all("allSettled", js.array(&pending)?)?))
            .await?;
        self.empty()
    }
    pub(super) fn dispose_effects(&self, args: &[J::Value]) -> JsResult<J> {
        let reason = self.arg(args, 0);
        self.task(move |s, job| async move {
            let pending = s.host(
                "memberKeys",
                &[s.get("memberEntries")?, s.field("effects", "cancel")?, reason],
            )?;
            job.wait_result(Ok(s.all("all", pending)?)).await?;
            s.empty()
        })
    }
}
