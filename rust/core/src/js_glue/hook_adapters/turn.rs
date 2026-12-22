use super::{Hooks, Js, JsResult, decision, is, overlay, text};
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Hooks<J> {
    pub(super) fn turn_hooks(&self, user: J::Value, history: J::Value, ready: J::Value) -> JsResult<J> {
        let js = self.js;
        let settings = js.record(&[
            ("user", user.clone()),
            ("history", history),
            ("ready", ready),
            ("continuations", js.number(0.0)),
            ("observed", js.boolean(false)),
            ("noticed", js.new_instance("Set", &[])?),
        ])?;
        let output = overlay(js, user, &[])?;
        for name in ["beforeStep", "afterToolBatch", "beforeCompletion", "onTurnEnd"] {
            let method = self.method(&settings, move |hooks, settings, args| {
                hooks.turn_method(name, settings, args)
            })?;
            js.set(&output, name, &method)?;
        }
        Ok(output)
    }

    fn turn_method(&self, name: &'static str, settings: J::Value, [context, signal, _]: [J::Value; 3]) -> JsResult<J> {
        let hooks = self.clone();
        promise(self.js, |job| async move {
            hooks.turn(&job, name, (settings, context, signal)).await
        })
    }

    async fn turn(
        &self,
        job: &Scope<J>,
        name: &str,
        (settings, context, signal): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let input = js.object()?;
        let (operation, fields): (&str, &[&str]) = match name {
            "beforeStep" => (
                "hookStep",
                &[
                    "position", "inspect", "refresh", "budget", "assert", "decide", "abort", "proceed", "flush",
                ],
            ),
            "afterToolBatch" => ("hookAdapterToolBatch", &["user", "emit", "assert", "block"]),
            "beforeCompletion" => (
                "hookAdapterComplete",
                &[
                    "user", "ready", "stop", "worker", "observe", "assert", "notify", "continue",
                ],
            ),
            _ => ("hookAdapterTurnEnd", &["user", "unobserved", "ready", "stop", "assert"]),
        };
        if matches!(name, "beforeCompletion" | "onTurnEnd") {
            js.set(&input, "continuations", &js.get(&settings, "continuations")?)?;
        }
        if name == "beforeCompletion" {
            js.set(&input, "limit", &js.get(&self.api, "continuationLimit")?)?;
        }
        let state = js.record(&[
            ("settings", settings),
            ("context", context),
            ("signal", signal),
            ("method", js.string(name)),
        ])?;
        let effects = self.effects(state.clone(), fields, Self::turn_effect)?;
        let result = job.wait_result(self.task(operation, input, effects)).await?;
        if name == "afterToolBatch" {
            return Ok(result);
        }
        js.get(&state, "decision")
    }

    fn turn_effect(&self, state: J::Value, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let settings = js.get(&state, "settings")?;
        let context = js.get(&state, "context")?;
        let history = js.get(&settings, "history")?;
        match name {
            "assert" => self.assert_running(),
            "block" => self.stopped(value),
            "ready" => js.invoke(&js.get(&settings, "ready")?, &js.undefined(), &[]),
            "observe" => self.write(&settings, "observed", js.boolean(true)),
            "position" => self.position(&state, &settings, (&context, &history)),
            "inspect" => self.inspect(history, js.get(&context, "signal")?),
            "refresh" => self.refresh(&state, &context, &history),
            "abort" => js.call(&js.get(&context, "signal")?, "throwIfAborted", &[]),
            "proceed" => Ok(js.boolean(is(js, &js.get(&state, "decision")?, "kind", "proceed")?)),
            "continue" => self.continue_turn(&state, &settings, value),
            "unobserved" => self.unobserved(&settings, &context),
            _ => {
                let hooks = self.clone();
                promise(
                    js,
                    |job| async move { hooks.turn_async(&job, &state, (name, value)).await },
                )
            }
        }
    }

    fn write(&self, state: &J::Value, key: &str, value: J::Value) -> JsResult<J> {
        self.js.set(state, key, &value)?;
        Ok(self.js.undefined())
    }

    fn position(
        &self,
        state: &J::Value,
        settings: &J::Value,
        (context, history): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        self.scope(
            "setPosition",
            &[js.record(&[("turn", js.get(context, "turn")?), ("step", js.get(context, "step")?)])?],
        )?;
        js.set(settings, "observed", &js.boolean(false))?;
        self.map("workerStops", "delete", std::slice::from_ref(&self.scope))?;
        self.write(state, "generation", js.call(history, "generation", &[])?)
    }

    fn refresh(&self, state: &J::Value, context: &J::Value, history: &J::Value) -> JsResult<J> {
        let js = self.js;
        let refreshed = if js.equal(&js.get(state, "generation")?, &js.call(history, "generation", &[])?) {
            context.clone()
        } else {
            let refreshed = overlay(js, context.clone(), &[])?;
            js.set(
                &refreshed,
                "messages",
                &self.api("normalizeToolPairing", &[js.call(history, "messages", &[])?])?,
            )?;
            js.set(&refreshed, "snapshot", &js.call(history, "snapshot", &[])?)?;
            refreshed
        };
        self.write(state, "refreshed", refreshed)
    }

    fn continue_turn(&self, state: &J::Value, settings: &J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let count = js.numeric(&js.get(settings, "continuations")?).unwrap_or_default();
        js.set(settings, "continuations", &js.number(count + 1.0))?;
        self.map("continuedWorkers", "add", std::slice::from_ref(&self.scope))?;
        self.write(
            state,
            "decision",
            js.record(&[
                ("kind", js.string("continue")),
                ("messages", js.array(&[self.api("hookContext", &[reason])?])?),
            ])?,
        )
    }

    fn unobserved(&self, settings: &J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        Ok(js.boolean(
            !js.truthy(&js.get(settings, "observed")?)
                && !js.truthy(&js.get(context, "canContinue")?)
                && is(
                    js,
                    &js.get(&js.get(context, "outcome")?, "reason")?,
                    "kind",
                    "completed",
                )?,
        ))
    }

    async fn turn_async(&self, job: &Scope<J>, state: &J::Value, (name, value): (&str, J::Value)) -> JsResult<J> {
        let js = self.js;
        let settings = js.get(state, "settings")?;
        let context = js.get(state, "context")?;
        match name {
            "user" | "decide" => self.user(job, state, name == "decide").await,
            "flush" => self.flush(job, &js.get(&settings, "history")?).await,
            "budget" => {
                self.budget(
                    job,
                    &settings,
                    (&js.get(state, "refreshed")?, js.get(&context, "signal")?),
                )
                .await
            }
            "stop" => decision(js, &self.stop(job, &context, value).await?),
            "worker" => {
                let text = js.get(&js.get(&context, "outcome")?, "text")?;
                decision(
                    js,
                    &self
                        .worker_stop(job, (text, value, js.get(&context, "signal")?))
                        .await?,
                )
            }
            "emit" => {
                let value = job
                    .wait_result(self.fire(
                        "PostToolBatch",
                        js.record(&[("calls", context)])?,
                        (js.get(state, "signal")?, js.undefined()),
                    ))
                    .await?;
                decision(js, &value)
            }
            "notify" => {
                job.wait_result(self.scope("notify", &[js.get(&value, "event")?, js.get(&value, "reason")?]))
                    .await?;
                Ok(js.undefined())
            }
            _ => Err(js.error("TypeError", "Unknown lifecycle turn effect")),
        }
    }

    async fn user(&self, job: &Scope<J>, state: &J::Value, decide: bool) -> JsResult<J> {
        let js = self.js;
        let user = js.get(&js.get(state, "settings")?, "user")?;
        let method = js.text(&js.get(state, "method")?).unwrap_or_default();
        let context = js.get(state, if decide { "refreshed" } else { "context" })?;
        if method == "afterToolBatch" {
            return job
                .wait_result(js.opt_call(&user, &method, &[context, js.get(state, "signal")?]))
                .await;
        }
        let mut answer = job.wait_result(js.opt_call(&user, &method, &[context])).await?;
        if decide && js.nullish(&answer) {
            answer = js.record(&[("kind", js.string("proceed"))])?;
        }
        self.write(state, "decision", answer.clone())?;
        Ok(js.boolean(!js.is_undefined(&answer)))
    }

    async fn flush(&self, job: &Scope<J>, history: &J::Value) -> JsResult<J> {
        let js = self.js;
        let messages = job.wait_result(self.scope("flush", &[])).await?;
        for message in js.elements(&messages)? {
            js.call(
                history,
                "append",
                &[js.record(&[("kind", js.string("user")), ("message", message)])?],
            )?;
        }
        Ok(js.undefined())
    }

    async fn budget(
        &self,
        job: &Scope<J>,
        settings: &J::Value,
        (context, signal): (&J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let noticed = js.get(settings, "noticed")?;
        for message in js.elements(&js.get(context, "messages")?)? {
            let source = js.get(&message, "source")?;
            if !is(js, &source, "kind", "app")? || !budget_producer(js, &source)? {
                continue;
            }
            if js.truthy(&js.call(&noticed, "has", &[js.get(&message, "id")?])?) {
                continue;
            }
            js.call(&noticed, "add", &[js.get(&message, "id")?])?;
            let payload = js.record(&[
                ("notificationType", js.string("budget-warning")),
                ("message", text(js, &message)?),
            ])?;
            job.wait_result(self.fire("Notification", payload, (signal.clone(), js.undefined())))
                .await?;
        }
        Ok(js.undefined())
    }

    async fn stop(&self, job: &Scope<J>, context: &J::Value, active: J::Value) -> JsResult<J> {
        let js = self.js;
        let payload = js.record(&[
            ("reason", js.get(&js.get(context, "outcome")?, "reason")?),
            ("lastAssistantMessage", js.get(&js.get(context, "outcome")?, "text")?),
            ("stopHookActive", js.boolean(js.truthy(&active))),
        ])?;
        let output = job
            .wait_result(self.fire("Stop", payload, (js.get(context, "signal")?, js.undefined())))
            .await?;
        js.opt_call(&js.get(context, "signal")?, "throwIfAborted", &[])?;
        Ok(output)
    }

    async fn worker_stop(&self, job: &Scope<J>, (text, active, signal): (J::Value, J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let identity = js.get(&self.scope, "identity")?;
        let agent = js.get(&identity, "agentId")?;
        let kind = js.get(&identity, "agentType")?;
        if js.is_undefined(&agent) {
            return Ok(js.undefined());
        }
        self.map("workerStops", "add", std::slice::from_ref(&self.scope))?;
        let payload = js.record(&[("agentId", agent)])?;
        if !js.is_undefined(&kind) {
            js.define(&payload, "agentType", &kind)?;
        }
        js.define(&payload, "lastAssistantMessage", &text)?;
        js.define(&payload, "stopHookActive", &js.boolean(js.truthy(&active)))?;
        let active_signal = if js.nullish(&signal) {
            let current = js.get(&self.scope, "signal")?;
            if js.truthy(&js.get(&current, "aborted")?) {
                js.get(&js.new_instance("AbortController", &[])?, "signal")?
            } else {
                js.get(&self.scope, "signal")?
            }
        } else {
            signal.clone()
        };
        let result = job
            .wait_result(self.fire("SubagentStop", payload, (active_signal, js.undefined())))
            .await?;
        js.opt_call(&signal, "throwIfAborted", &[])?;
        Ok(result)
    }

    async fn finish_worker(&self, job: &Scope<J>, text: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(&self.scope, "workerStarted")?)
            && !js.truthy(&self.map("workerStops", "has", std::slice::from_ref(&self.scope))?)
        {
            let active = self.map("continuedWorkers", "has", std::slice::from_ref(&self.scope))?;
            self.worker_stop(job, (text, active, js.undefined())).await?;
        }
        Ok(js.undefined())
    }

    pub(super) fn notify(&self, finish: bool, input: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        promise(self.js, |job| async move {
            if finish {
                hooks.finish_worker(&job, input).await
            } else {
                hooks.notify_event(&job, &input).await
            }
        })
    }

    async fn notify_event(&self, job: &Scope<J>, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let end = is(js, event, "type", "turn-end")?;
        if end {
            self.finish_worker(job, js.get(&js.get(event, "outcome")?, "text")?)
                .await?;
        }
        if js.truthy(&js.get(&js.get(&self.scope, "signal")?, "aborted")?)
            || !end && !is(js, event, "type", "user-input-request")?
        {
            return Ok(js.undefined());
        }
        let reason = if end {
            js.get(&js.get(event, "outcome")?, "reason")?
        } else {
            js.undefined()
        };
        let input = js.record(&[
            ("type", js.get(event, "type")?),
            ("reason", js.opt_get(&reason, "kind")?),
        ])?;
        if is(js, &reason, "kind", "budget-exhausted")? {
            js.define(&input, "budget", &js.get(&reason, "budget")?)?;
        }
        let output = self.api("agentPolicy", &[js.string("hookNotifications"), input])?;
        if is(js, &output, "event", "Notification")? {
            job.wait_result(self.fire(
                "Notification",
                js.get(&output, "payload")?,
                (js.undefined(), js.undefined()),
            ))
            .await?;
        }
        if is(js, &output, "event", "StopFailure")? && is(js, &reason, "kind", "error")? {
            let payload = js.record(&[("reason", reason.clone()), ("error", js.get(&reason, "failure")?)])?;
            job.wait_result(self.fire("StopFailure", payload, (js.undefined(), js.undefined())))
                .await?;
        }
        self.assert_running()
    }
}

fn budget_producer<J: Js>(js: J, source: &J::Value) -> JsResult<J, bool> {
    let value = js.global_call("String", &[js.get(source, "producer")?])?;
    Ok(matches!(
        js.text(&value).as_deref(),
        Some("tool-loop-token-guard" | "tool-loop-step-guard" | "tool-loop-budget-guard")
    ))
}
