use super::{Js, JsResult, Pipeline, overlay};
use crate::js_glue::promise::{Scope, promise};

struct Deadline<J: Js> {
    signal: J::Value,
    parent: J::Value,
    teardown: J::Value,
    timeout: J::Value,
    controller: J::Value,
    dispose: J::Value,
}

impl<J: Js> Pipeline<J> {
    pub(super) async fn run(&self, scope: &Scope<J>, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let parent = js.get(&options, "signal")?;
        if self.aborted(&parent)? {
            return self.cancelled();
        }
        let teardown = js.get(&options, "teardownTimeoutMs")?;
        let teardown = if js.nullish(&teardown) {
            js.number(30_000.0)
        } else {
            teardown
        };
        let teardown = self.hook("positiveSafeInteger", &[teardown, js.string("teardownTimeoutMs")])?;
        let deadline = self.deadline(parent, js.get(&options, "defaultTimeoutMs")?, teardown)?;
        let result = self.run_with_signal(scope, options, &deadline).await;
        if !js.is_undefined(&deadline.dispose) {
            js.invoke(&deadline.dispose, &js.undefined(), &[])?;
        }
        result
    }

    async fn run_with_signal(&self, scope: &Scope<J>, options: J::Value, deadline: &Deadline<J>) -> JsResult<J> {
        let js = self.js;
        let options = overlay(js, options, &[("signal", deadline.signal.clone())])?;
        self.set_if_defined(&options, "defaultTimeoutMs", deadline.timeout.clone())?;
        js.set(&options, "teardownTimeoutMs", &deadline.teardown)?;
        let hooks = self.hooks.clone();
        let pending = promise(js, move |scope| async move {
            Self { js, hooks }.run_internal(&scope, options).await
        })?;
        let race = super::race(js, pending.clone(), deadline.signal.clone(), false)?;
        let rejected = match scope.wait_result(Ok(race)).await {
            Ok(value) => return Ok(value),
            Err(error) if !self.aborted(&deadline.signal)? => return Err(error),
            Err(error) => error,
        };
        self.after_cancel(scope, deadline, (pending, rejected)).await
    }

    async fn after_cancel(
        &self,
        scope: &Scope<J>,
        deadline: &Deadline<J>,
        (pending, rejected): (J::Value, J::Error),
    ) -> JsResult<J> {
        let js = self.js;
        let settled = self.hook("waitForSettlement", &[pending.clone(), deadline.teardown.clone()])?;
        if !js.truthy(&scope.wait_result(Ok(settled)).await?) {
            let message = self.concat(
                "tool pipeline ignored cancellation for more than ",
                deadline.teardown.clone(),
                "ms; the in-process operation may still be running",
            )?;
            let options = js.record(&[("cause", js.caught(rejected)?)])?;
            let error = js.call(
                &js.get(&self.hooks, "ToolError")?,
                "fatal",
                &[message, js.string("TOOL_TEARDOWN_TIMEOUT"), options],
            )?;
            return Err(js.throw(error));
        }
        if !js.is_undefined(&deadline.controller)
            && self.aborted(&js.get(&deadline.controller, "signal")?)?
            && !self.aborted(&deadline.parent)?
        {
            let message = self.concat(
                "the tool pipeline exceeded its ",
                deadline.timeout.clone(),
                "ms time limit",
            )?;
            return self.failure(message, "TOOL_TIMEOUT");
        }
        scope.wait_result(Ok(pending)).await
    }

    async fn run_internal(&self, scope: &Scope<J>, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let prepared = self.hook("prepareToolEffects", &[options])?;
        let authorize = self.promise_authorize(prepared)?;
        let authorization = scope.wait_result(Ok(authorize)).await?;
        if js.equal(&js.get(&authorization, "kind")?, &js.string("final")) {
            return js.get(&authorization, "result");
        }
        let call = js.get(&authorization, "call")?;
        let hooks = self.hooks.clone();
        let body_call = call.clone();
        let body = promise(js, move |scope| async move {
            Self { js, hooks }.body(&scope, body_call, js.undefined()).await
        })?;
        self.finalize(scope, call, scope.wait_result(Ok(body)).await?).await
    }

    fn promise_authorize(&self, prepared: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        promise(js, move |scope| async move {
            Self { js, hooks }.authorize(&scope, prepared).await
        })
    }

    fn deadline(&self, parent: J::Value, value: J::Value, teardown: J::Value) -> JsResult<J, Deadline<J>> {
        let js = self.js;
        let mut signals = vec![parent.clone()];
        let (controller, timeout, dispose) = if js.is_undefined(&value) {
            (js.undefined(), js.undefined(), js.undefined())
        } else {
            let timeout = self.hook("positiveSafeInteger", &[value, js.string("defaultTimeoutMs")])?;
            if js.numeric(&timeout).is_some_and(|value| value > f64::from(u32::MAX)) {
                return Err(js.error("RangeError", "defaultTimeoutMs exceeds the supported timeout range"));
            }
            let controller = js.new_instance("AbortController", &[])?;
            signals.push(js.get(&controller, "signal")?);
            let dispose = self.timeout_task(&controller, timeout.clone())?;
            (controller, timeout, dispose)
        };
        let signal = js.call(&js.global_value("AbortSignal")?, "any", &[js.array(&signals)?])?;
        Ok(Deadline {
            signal,
            parent,
            teardown,
            timeout,
            controller,
            dispose,
        })
    }

    fn timeout_task(&self, controller: &J::Value, timeout: J::Value) -> JsResult<J> {
        let js = self.js;
        let expire = js.function(move |[controller, _, _]| {
            let error = js.new_instance(
                "DOMException",
                &[
                    js.string("The operation was aborted due to timeout"),
                    js.string("TimeoutError"),
                ],
            )?;
            js.call(&controller, "abort", &[error])
        })?;
        let expire = js.call(&expire, "bind", &[js.undefined(), controller.clone()])?;
        let schedule = js.function(move |[delay, expire, _]| {
            let timer = js.timer(js.numeric(&delay).unwrap_or_default(), &expire)?;
            if js.type_of(&timer) == crate::js_glue::Type::Object && js.has(&timer, "unref")? {
                js.call(&timer, "unref", &[])?;
            }
            let clear = js.function(move |[timer, _, _]| {
                js.clear_timer(timer)?;
                Ok(js.undefined())
            })?;
            js.call(&clear, "bind", &[js.undefined(), timer])
        })?;
        self.hook("startToolTimer", &[timeout, expire, schedule])
    }
}
