use super::{
    Js, JsResult, Type,
    callback::CallbackScope,
    promise::{Scope, promise},
    sync_policy,
};
use serde_json::{Value, json};

#[derive(Clone)]
struct Round<J: Js> {
    js: J,
    context: J::Value,
    state: J::Value,
    hooks: J::Value,
    phase: J::Value,
    forced: J::Value,
}

pub(super) fn drive<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let round = Round {
        js,
        context: js.get(args, "0")?,
        state: js.record(&[("final", js.get(args, "3")?)])?,
        hooks: js.get(args, "5")?,
        phase: js.get(args, "2")?,
        forced: js.get(args, "4")?,
    };
    let operation = js.get(args, "1")?;
    let field = js.text(&js.get(args, "6")?);
    promise(js, |scope| async move {
        let result = round.run(&scope, operation).await?;
        match field.as_deref() {
            Some("final") => js.get_static(&result, "final"),
            Some("reason") => js.get_static(&result, "reason"),
            _ => Ok(result),
        }
    })
}

impl<J: Js> Round<J> {
    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.hooks, name)?, &js.undefined(), args)
    }

    fn get(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.context, name)
    }

    fn current(&self) -> JsResult<J> {
        self.js.get_static(&self.state, "final")
    }

    fn field(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.current()?, name)
    }

    async fn run(&self, scope: &Scope<J>, operation: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut lifetime = CallbackScope::new(js);
        let callbacks = js.new_instance("Map", &[])?;
        for name in [
            "prompt",
            "request",
            "error",
            "usageRequired",
            "usageUnavailable",
            "aborted",
            "retryBudget",
            "admit",
            "retryHook",
            "grantRetry",
            "unanswered",
            "retain",
            "consumeRetry",
            "commit",
        ] {
            let round = self.clone();
            let callback = lifetime.function(move |[value, _, _]| round.effect(name, value))?;
            js.call_static(&callbacks, "set", &[js.string(name), callback])?;
        }
        let runtime = self.hook("requireRustRuntime", &[])?;
        let task = js.call_static(
            &runtime,
            "agentRoundTask",
            &[js.stringify(js.record(&[("operation", operation)])?)?],
        )?;
        let host = self.hook("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let options = js.record(&[("opaqueErrors", js.boolean(true))])?;
        scope
            .wait_result(self.hook("runRustTask", &[task, host, options]))
            .await?;
        js.record(&[
            ("final", self.current()?),
            ("reason", js.get_static(&self.state, "reason")?),
        ])
    }

    fn effect(&self, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "prompt" => self.prompt(&value),
            "request" | "retryHook" | "commit" => {
                let round = self.clone();
                promise(js, |scope| async move { round.async_effect(&scope, name).await })
            }
            "error" => Ok(js.boolean(js.equal(&self.finish_kind()?, &js.string("error")))),
            "usageRequired" | "usageUnavailable" => Ok(js.boolean(js.truthy(&self.field(name)?))),
            "aborted" => js.get_static(&self.get("signal")?, "aborted"),
            "retryBudget" => {
                let value = self.get("retriedRounds")?;
                let retries = if js.type_of(&value) == Type::Number {
                    value
                } else {
                    js.global_call("Number", &[value])?
                };
                Ok(js.boolean(crate::execution::policy::turn_steps_available(
                    true,
                    js.numeric(&retries).unwrap_or(f64::NAN),
                    8.0,
                    false,
                )))
            }
            "admit" => Ok(js.boolean(js.is_undefined(&js.call_static(
                &self.context,
                "admissionStop",
                &[self.field("report")?],
            )?))),
            "grantRetry" => {
                self.increment("grantedRetries")?;
                self.retain_report()?;
                self.consume_retry()
            }
            "unanswered" => Ok(js.boolean(self.unanswered()?)),
            "retain" => self.retain(),
            _ => self.consume_retry(),
        }
    }

    async fn async_effect(&self, scope: &Scope<J>, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "request" => {
                let config = js.object()?;
                for key in ["options", "signal", "emit", "emitMaintenance", "root", "turn"] {
                    js.set_static(&config, key, &self.get(key)?)?;
                }
                js.set_static(&config, "step", &self.next("steps")?)?;
                js.set_static(&config, "phase", &self.phase)?;
                js.set_static(&config, "position", &js.call_static(&self.context, "position", &[])?)?;
                let round = scope
                    .wait_result(self.hook("requestModelRound", &[self.context.clone(), config]))
                    .await?;
                js.set_static(&self.state, "final", &round)?;
            }
            "retryHook" => {
                let result = scope
                    .wait_result(self.hook(
                        "requestRetryDecision",
                        &[self.context.clone(), self.current()?, self.next("steps")?],
                    ))
                    .await?;
                return Ok(js.boolean(js.equal(&result, &js.string("retry"))));
            }
            _ => self.commit(scope).await?,
        }
        Ok(js.undefined())
    }

    fn prompt(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let producer = js.get_static(value, "producer")?;
        let text = js.get_static(value, "text")?;
        let message = self.hook(
            "createUserMessage",
            &[js.record(&[
                (
                    "source",
                    js.record(&[("kind", js.string("app")), ("producer", producer)])?,
                ),
                (
                    "content",
                    js.array(&[js.record(&[("type", js.string("text")), ("text", text)])?])?,
                ),
            ])?],
        )?;
        js.call_static(
            &self.history()?,
            "append",
            &[js.record(&[("kind", js.string("user")), ("message", message)])?],
        )?;
        Ok(js.undefined())
    }

    fn history(&self) -> JsResult<J> {
        self.js.get_static(&self.get("options")?, "history")
    }

    fn next(&self, field: &'static str) -> JsResult<J> {
        Ok(self
            .js
            .number(self.js.numeric(&self.get(field)?).unwrap_or(f64::NAN) + 1.0))
    }

    fn increment(&self, field: &'static str) -> JsResult<J, ()> {
        self.js.set_static(&self.context, field, &self.next(field)?)
    }

    fn consume_retry(&self) -> JsResult<J> {
        self.increment("steps")?;
        self.increment("retriedRounds")?;
        Ok(self.js.undefined())
    }

    fn retain_report(&self) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&self.field("report")?) {
            js.call_static(&self.get("modelCallReports")?, "push", &[self.field("report")?])?;
        }
        Ok(())
    }

    fn retain(&self) -> JsResult<J> {
        let js = self.js;
        self.retain_report()?;
        if !js.is_undefined(&self.field("message")?) {
            let history = self.history()?;
            let entry = js.record(&[("kind", js.string("assistant")), ("message", self.field("message")?)])?;
            if !js.is_undefined(&self.field("usage")?) {
                js.set_static(&entry, "usage", &self.field("usage")?)?;
            }
            self.hook("recordAssistant", &[history, entry])?;
        }
        Ok(js.undefined())
    }

    fn finish_kind(&self) -> JsResult<J> {
        self.js.get_static(&self.field("finish")?, "kind")
    }

    fn failure(&self) -> JsResult<J> {
        self.js.get_static(&self.field("finish")?, "failure")
    }

    fn invalid_call(&self) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.equal(
            &js.get_static(&self.failure()?, "code")?,
            &js.string("INVALID_TOOL_CALL"),
        ))
    }

    fn blocks(&self) -> JsResult<J> {
        let js = self.js;
        let content = js.opt_get_static(&self.field("message")?, "content")?;
        if js.nullish(&content) {
            js.array(&[])
        } else {
            Ok(content)
        }
    }

    fn has_text(&self, value: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(!js.equal(&js.call_static(value, "trim", &[])?, &js.string("")))
    }

    fn has_image(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.hook("hasImageOutput", &[self.blocks()?])?))
    }

    fn unanswered(&self) -> JsResult<J, bool> {
        let js = self.js;
        if js.equal(&self.finish_kind()?, &js.string("stop"))
            && !self.has_text(&self.hook("textOf", &[self.blocks()?])?)?
            && !self.has_image()?
        {
            return Ok(true);
        }
        Ok(js.equal(&self.finish_kind()?, &js.string("error")) && self.invalid_call()?)
    }

    async fn commit(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        self.increment("steps")?;
        self.retain()?;
        if !js.is_undefined(&self.field("message")?) {
            let event = js.record(&[
                ("type", js.string("assistant-message")),
                ("message", self.field("message")?),
                ("trace", self.field("trace")?),
            ])?;
            scope
                .wait_result(js.call_static(&self.context, "emit", &[event]))
                .await?;
            scope
                .wait_result(self.hook("emitAssistantContent", &[self.current()?, self.get("emit")?]))
                .await?;
            let text = self.hook("textOf", &[js.get_static(&self.field("message")?, "content")?])?;
            js.set_static(&self.context, "text", &text)?;
        } else if !js.is_undefined(&self.forced) {
            js.set_static(&self.context, "text", &js.string(""))?;
        }
        js.set_static(&self.state, "reason", &self.reason()?)
    }

    fn reason(&self) -> JsResult<J> {
        let js = self.js;
        let mut original = js.undefined();
        let forced = sync_policy::encode(js, self.forced.clone())?;
        let reason = sync_policy::agent(js, "turnFinalOutcome", &forced, |name, _| {
            match name {
                "aborted" => {
                    return Ok(json!(
                        js.equal(&js.get_static(&self.get("signal")?, "aborted")?, &js.boolean(true))
                    ));
                }
                "kind" => return sync_policy::text(js, self.finish_kind()?),
                "invalidCall" => return Ok(json!(self.invalid_call()?)),
                "clear" => js.set_static(&self.context, "text", &js.string(""))?,
                "failure" => original = js.record(&[("kind", js.string("error")), ("failure", self.failure()?)])?,
                "usageRequired" => return Ok(json!(js.truthy(&self.field("usageRequired")?))),
                "usageUnavailable" => return Ok(json!(js.truthy(&self.field("usageUnavailable")?))),
                "usageStop" => original = self.usage_stop()?,
                "hasText" => return Ok(json!(self.has_text(&self.get("text")?)?)),
                _ => return Ok(json!(self.has_image()?)),
            }
            Ok(Value::Null)
        })?;
        if reason.is_null() {
            Ok(original)
        } else {
            sync_policy::decode(js, reason)
        }
    }

    fn usage_stop(&self) -> JsResult<J> {
        let js = self.js;
        let value = self.hook(
            "accountingUsageStop",
            &[js.get_static(&self.get("options")?, "accounting")?],
        )?;
        if !js.nullish(&value) {
            return Ok(value);
        }
        let id = js.opt_get_static(&self.field("report")?, "modelCallId")?;
        let id = if js.nullish(&id) { js.string("unknown") } else { id };
        js.record(&[("kind", js.string("usage-unavailable")), ("modelCallId", id)])
    }
}
