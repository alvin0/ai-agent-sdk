use super::{Js, JsResult};
use crate::js_glue::promise::{Scope, promise};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let retry = js.truthy(&js.get(args, "0")?);
    let input = js.get(args, "1")?;
    let round = js.get(args, "2")?;
    let step = js.get(args, "3")?;
    promise(js, move |scope| async move {
        let ctx = if retry {
            js.get(&input, "finalContext")?
        } else {
            input.clone()
        };
        let request = Request {
            js,
            ctx,
            round,
            step,
            hooks,
        };
        if retry {
            request.retry(&scope, &input).await
        } else {
            request.decision(&scope).await
        }
    })
}

struct Request<J: Js> {
    js: J,
    ctx: J::Value,
    round: J::Value,
    step: J::Value,
    hooks: J::Value,
}

impl<J: Js> Request<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.ctx, key)
    }

    fn finish(&self) -> JsResult<J> {
        self.js.get(&self.round, "finish")
    }

    fn failed(&self) -> JsResult<J, bool> {
        Ok(self
            .js
            .equal(&self.js.get(&self.finish()?, "kind")?, &self.js.string("error")))
    }

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.get("signal")?, "aborted")?))
    }

    async fn decision(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        if !self.failed()? {
            return Ok(js.string("fail"));
        }
        let options = self.get("options")?;
        let hook = js.opt_get(&js.get(&options, "hooks")?, "onRequestError")?;
        let input = self.hook_input()?;
        let signal = self.get("signal")?;
        let guard = js.record(&[("signal", signal), ("name", js.string("onRequestError"))])?;
        let pending = js.call(
            &self.hooks,
            "runOptionalHook",
            &[hook, js.array(&[input])?, self.get("options")?, guard],
        )?;
        match scope.wait_result(Ok(pending)).await {
            Ok(value) => Ok(value),
            Err(error) => {
                let error = js.caught(error)?;
                if self.aborted()? {
                    Ok(js.string("fail"))
                } else {
                    Err(js.throw(error))
                }
            }
        }
    }

    fn hook_input(&self) -> JsResult<J> {
        let js = self.js;
        let view = js.record(&[
            ("turn", self.get("turn")?),
            ("step", self.step.clone()),
            ("failure", js.get(&self.finish()?, "failure")?),
            ("consecutiveFailures", self.get("consecutiveFailures")?),
            ("retries", self.get("grantedRetries")?),
            (
                "snapshot",
                js.call(&js.get(&self.get("options")?, "history")?, "snapshot", &[])?,
            ),
            ("signal", self.get("signal")?),
        ])?;
        let logger = js.get(&self.get("options")?, "logger")?;
        if !js.is_undefined(&logger) {
            js.define(&view, "logger", &js.get(&self.get("options")?, "logger")?)?;
        }
        js.define(&view, "emit", &self.get("emitMaintenance")?)?;
        Ok(view)
    }

    async fn retry(&self, scope: &Scope<J>, retry: &J::Value) -> JsResult<J> {
        let js = self.js;
        let commit = || js.call(retry, "commitRound", &[]);
        let admission = js.call(&self.ctx, "admissionStop", &[])?;
        if !js.is_undefined(&admission) {
            scope.wait_result(commit()).await?;
            return Ok(admission);
        }
        let decision = self.decision(scope).await?;
        let maintenance = js.call(
            &self.hooks,
            "accountingUsageStop",
            &[js.get(&self.get("options")?, "accounting")?],
        )?;
        if !js.is_undefined(&maintenance) {
            scope.wait_result(commit()).await?;
            return if self.aborted()? {
                js.record(&[("kind", js.string("aborted"))])
            } else {
                Ok(maintenance)
            };
        }
        if js.equal(&decision, &js.string("retry")) && !self.aborted()? && self.retry_slot(retry)? {
            return Ok(js.string("retry"));
        }
        scope.wait_result(commit()).await?;
        if self.aborted()? {
            return js.record(&[("kind", js.string("aborted"))]);
        }
        if !self.failed()? {
            return Err(js.error("Error", "request retry requires a failed model round"));
        }
        js.record(&[
            ("kind", js.string("error")),
            ("failure", js.get(&self.finish()?, "failure")?),
        ])
    }

    fn retry_slot(&self, retry: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let retried = js.numeric(&self.get("retriedRounds")?).unwrap_or(f64::NAN);
        let free = f64::from(crate::agent_loop::request_limits::MAX_FREE_REQUEST_RETRIES);
        if retried < free {
            js.set(&self.ctx, "retriedRounds", &js.number(retried + 1.0))?;
        }
        let steps = js.numeric(&js.call(retry, "workSteps", &[])?).unwrap_or(f64::NAN);
        let limit = js.numeric(&js.get(retry, "limit")?).unwrap_or(f64::NAN);
        if steps < limit {
            let granted = js.numeric(&self.get("grantedRetries")?).unwrap_or(f64::NAN);
            js.set(&self.ctx, "grantedRetries", &js.number(granted + 1.0))?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
