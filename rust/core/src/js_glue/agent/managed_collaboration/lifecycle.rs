use super::{Collaboration, Js, JsResult};
use crate::js_glue::{promise::Scope, team_signals::combine};

impl<J: Js> Collaboration<J> {
    pub(super) fn join(&self, quiet: bool, caller: J::Value) -> JsResult<J> {
        let js = self.js;
        let operation = combine(js, &[self.host("signal")?, caller])?;
        let check = js.function(move |[signal, _, _]| js.call(&signal, "throwIfAborted", &[]))?;
        let check = js.bind_private(&check, &[js.undefined(), operation.clone()])?;
        let members = self.bind(|state, [signal, _, _, _]| state.host_call("joinMembers", &[signal]))?;
        let lead = self.bind(|state, [signal, _, _, _]| state.team_call("whenIdle", &[state.host("lead")?, signal]))?;
        let callbacks = js.record(&[
            ("checkSignal", check),
            (
                "epoch",
                self.bind(|state, _| state.state("managedCollaborationEpoch", &[]))?,
            ),
            (
                "members",
                js.bind_private(&members, &[js.undefined(), operation.clone()])?,
            ),
            ("lead", js.bind_private(&lead, &[js.undefined(), operation])?),
        ])?;
        let task = if quiet {
            "collaborationQuiet"
        } else {
            "collaborationJoin"
        };
        self.helper("managedTask", &[js.string(task), callbacks])
    }

    pub(super) async fn lead_end(self, scope: Scope<J>, can_continue: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(&self.host("signal")?, "aborted")?) {
            return Ok(js.undefined());
        }
        if !js.truthy(&can_continue) || js.equal(&js.opt_get(&signal, "aborted")?, &js.boolean(true)) {
            let reason = js.new_instance("Error", &[js.string("collaboration lead stopped")])?;
            scope.wait_result(self.host_call("cancelMembers", &[reason])).await?;
            return Ok(js.undefined());
        }
        let work = self.host_call("initialWork", &[])?;
        if js.numeric(&js.get(&work, "length")?).unwrap_or_default() <= 0.0
            && !js.truthy(&self.state("managedCollaborationOutstanding", &[])?)
        {
            return Ok(js.undefined());
        }
        let timeout = self.get("joinTimeoutMs")?;
        let deadline = if js.is_undefined(&timeout) {
            js.get(&js.new_instance("AbortController", &[])?, "signal")?
        } else {
            js.call(&js.global_value("AbortSignal")?, "timeout", &[timeout])?
        };
        let waiting = || {
            let operation = combine(js, &[signal.clone(), self.host("signal")?, deadline.clone()])?;
            self.join(false, operation)
        };
        if let Err(error) = scope.wait_result(waiting()).await {
            self.handle_join_error(&scope, [signal, deadline], error).await?;
            return Ok(js.undefined());
        }
        if js.truthy(&self.state("managedCollaborationJoined", &[])?) {
            self.host_call(
                "injectLead",
                &[js.string(concat!(
                    "All collaboration members are idle. Read task_list for shared findings and any ",
                    "unfinished tasks, then synthesize the answer or explicitly resume needed work.",
                ))],
            )?;
        }
        Ok(js.undefined())
    }

    async fn handle_join_error(
        &self,
        scope: &Scope<J>,
        [signal, deadline]: [J::Value; 2],
        error: J::Error,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let reason = js.caught(error)?;
        scope
            .wait_result(self.host_call("cancelMembers", &[reason.clone(), js.get(&deadline, "aborted")?]))
            .await?;
        let operation = combine(js, &[signal, self.host("signal")?])?;
        if js.truthy(&js.get(&operation, "aborted")?) {
            return Ok(());
        }
        if !js.truthy(&js.get(&deadline, "aborted")?) {
            return Err(js.throw(reason));
        }
        self.timeline(&[
            ("kind", js.string("budget")),
            ("member", self.host("lead")?),
            ("budget", js.string("collaboration-join")),
            ("action", js.string("exhausted")),
            ("limit", self.get("joinTimeoutMs")?),
        ])?;
        self.host_call(
            "injectLead",
            &[js.string(concat!(
                "Collaboration join deadline expired. Active members, including pending workers, ",
                "were cancelled; read task_list and report unfinished work explicitly.",
            ))],
        )?;
        self.state("managedCollaborationJoined", &[])?;
        Ok(())
    }

    pub(super) async fn run_lead(self, scope: Scope<J>, run: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let invoked = self.user_call("collaborationLead", [js.undefined(), run], &[]);
        let result = match invoked {
            Ok(pending) => scope.wait_result(Ok(pending)).await,
            Err(error) => Err(error),
        };
        let result = match result {
            Ok(response) => Ok(response),
            Err(error) => {
                let reason = js.caught(error)?;
                match scope
                    .wait_result(self.host_call("cancelMembers", std::slice::from_ref(&reason)))
                    .await
                {
                    Ok(_) => Err(js.throw(reason)),
                    Err(error) => Err(error),
                }
            }
        };
        if js.truthy(&js.get(&signal, "aborted")?) {
            scope
                .wait_result(self.host_call("cancelMembers", &[js.get(&signal, "reason")?]))
                .await?;
        }
        result
    }
}
