use super::{Js, JsResult, Scope, Wake, Work, concat};

impl<J: Js> Work<J> {
    pub(super) async fn cancel(self, scope: Scope<J>, member: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let task = if self.remote(&member)? {
            self.cancel_remote(&member, &reason)?;
            js.get(&member, "tail")?
        } else {
            Wake::get(js, &member)?.cancel_remaining(true)?;
            let controller = js.get(&member, "wakeController")?;
            let task = js.get(&member, "wakeTask")?;
            js.opt_call(&controller, "abort", &[reason])?;
            if js.is_undefined(&task) {
                return Ok(js.undefined());
            }
            task
        };
        let timeout = self.option("disposeTimeoutMs")?;
        let message = concat(
            js,
            "A2A member '",
            &[
                js.get(&member, "name")?,
                js.string("' did not cancel within "),
                self.option("disposeTimeoutMs")?,
                js.string("ms"),
            ],
        )?;
        scope
            .wait_result(self.helper(
                "withTimeout",
                &[task, timeout, message, js.string("TEAM_CANCELLATION_TIMEOUT")],
            ))
            .await?;
        Ok(js.undefined())
    }

    fn cancel_remote(&self, member: &J::Value, reason: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let iter = js.call(&js.get(member, "controllers")?, "values", &[])?;
        loop {
            let entry = js.call(&iter, "next", &[])?;
            if js.truthy(&js.get(&entry, "done")?) {
                return Ok(());
            }
            js.call(&js.get(&entry, "value")?, "abort", std::slice::from_ref(reason))?;
        }
    }

    pub(super) fn dispose(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.get("disposeTask")?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        self.set("disposed", &js.boolean(true))?;
        js.call(&self.get("lifecycle")?, "abort", std::slice::from_ref(&reason))?;
        let local = self.iterable(self.host("localMembers", &[])?)?;
        let remote = self.iterable(self.host("remoteMembers", &[])?)?;
        let can_wait = !remote.is_empty() || self.has_wakes(&local)?;
        let mut pending = Vec::with_capacity(local.len() + remote.len());
        for member in local.into_iter().chain(remote) {
            let options = self.get("options")?;
            let cancel = js.get(&options, "cancelMember")?;
            pending.push(js.invoke(&cancel, &options, &[js.get(&member, "name")?, reason.clone()])?);
        }
        let results = js.call(&js.global_value("Promise")?, "allSettled", &[js.array(&pending)?])?;
        let hooks = self.hooks.clone();
        let complete = js.function(move |[instance, results, _]| {
            Self {
                js,
                instance,
                hooks: hooks.clone(),
            }
            .complete(&results)
        })?;
        let complete = js.bind_private(&complete, &[js.undefined(), self.instance.clone()])?;
        let settled = js.call(&results, "then", &[complete])?;
        let task = if can_wait {
            let timeout = self.option("disposeTimeoutMs")?;
            self.helper(
                "withTimeout",
                &[
                    settled,
                    timeout,
                    self.dispose_message()?,
                    js.string("TEAM_DISPOSE_TIMEOUT"),
                ],
            )?
        } else {
            settled
        };
        self.set("disposeTask", &task)?;
        Ok(task)
    }

    fn has_wakes(&self, members: &[J::Value]) -> JsResult<J, bool> {
        let js = self.js;
        for member in members {
            if !js.is_undefined(&js.get(member, "wakeTask")?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn complete(&self, results: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.host("clear", &[])?;
        let outcomes = results.clone();
        let rejected = js.function(move |[_, index, _]| {
            let key = js.global_call("String", &[index])?;
            let result = js.get(&outcomes, &js.text(&key).unwrap_or_default())?;
            Ok(js.boolean(js.equal(&js.get(&result, "status")?, &js.string("rejected"))))
        })?;
        let index = self.helper(
            "agentPolicy",
            &[js.string("teamDisposalFailure"), js.get(results, "length")?, rejected],
        )?;
        if js.nullish(&index) {
            return Ok(js.undefined());
        }
        let key = js.global_call("String", &[index])?;
        let result = js.get(results, &js.text(&key).unwrap_or_default())?;
        let args = [
            self.dispose_message()?,
            js.string("TEAM_DISPOSE_TIMEOUT"),
            js.record(&[("cause", js.get(&result, "reason")?)])?,
        ];
        let error = js.construct(&js.get(&self.hooks, "AgentSdkError")?, &args)?;
        Err(js.throw(error))
    }

    fn dispose_message(&self) -> JsResult<J> {
        let js = self.js;
        concat(
            js,
            "A2A team '",
            &[
                self.option("id")?,
                js.string("' did not dispose within "),
                self.option("disposeTimeoutMs")?,
                js.string("ms"),
            ],
        )
    }
}
