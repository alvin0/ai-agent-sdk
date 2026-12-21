use super::{Driver, Js, JsResult, overlay, values};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise, race_abort},
};

impl<J: Js> Driver<J> {
    pub(super) fn invoke(&self, registration: J::Value, input: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let driver = self.clone();
        promise(js, |job| async move {
            driver.invoke_async(&job, &registration, (input, &policy)).await
        })
    }

    async fn invoke_async(
        &self,
        job: &Scope<J>,
        registration: &J::Value,
        (input, policy): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let name = js.get(policy, "name")?;
        let operation = if js.truthy(&js.get(registration, "async")?) {
            js.undefined()
        } else {
            self.start(name)?
        };
        let controller = js.new_instance("AbortController", &[])?;
        let result = self
            .invoke_with_deadline(job, registration, (input, policy, &controller))
            .await;
        match result {
            Ok(output) => js.record(&[("output", output), ("operation", operation)]),
            Err(error) => {
                js.caught(error)?;
                self.failed(registration, policy, (&controller, operation))
            }
        }
    }

    async fn invoke_with_deadline(
        &self,
        job: &Scope<J>,
        registration: &J::Value,
        (input, policy, controller): (J::Value, &J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let timeout = self.timeout(registration)?;
        let timer = self.schedule(controller, js.get(policy, "name")?, &timeout)?;
        let result = async {
            let signal = js.combine_abort_signals(&[js.get(policy, "parent")?, js.get(controller, "signal")?])?;
            js.call(&signal, "throwIfAborted", &[])?;
            let value = self.handler(job, registration, (input, signal)).await?;
            let async_hook = js.equal(&js.get(registration, "async")?, &js.boolean(true));
            values::validate(&self.hooks, js.get(policy, "event")?, value, async_hook)
        }
        .await;
        js.clear_timer(timer)?;
        result
    }

    fn timeout(&self, registration: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let value = js.get(registration, "timeoutMs")?;
        let facts = js.record(&[
            ("default", js.boolean(js.nullish(&value))),
            (
                "timeout",
                if js.type_of(&value) == Type::Number {
                    value
                } else {
                    js.null()
                },
            ),
        ])?;
        self.hooks.api("agentPolicy", &[js.string("hookTimeout"), facts])
    }

    fn schedule(&self, controller: &J::Value, name: J::Value, timeout: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let message = js.call(
            &js.string("hook "),
            "concat",
            &[name, js.string(" timed out after "), timeout.clone(), js.string("ms")],
        )?;
        let error = js.new_instance("Error", &[message])?;
        let data = js.record(&[("controller", controller.clone()), ("error", error)])?;
        let expire = bind_callback(js, &data, move |[state, _, _]| {
            js.call(&js.get(&state, "controller")?, "abort", &[js.get(&state, "error")?])
        })?;
        js.timer(js.numeric(timeout).unwrap_or_default(), &expire)
    }

    async fn handler(
        &self,
        job: &Scope<J>,
        registration: &J::Value,
        (input, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let data = js.record(&[
            ("registration", registration.clone()),
            ("input", input),
            ("signal", signal.clone()),
        ])?;
        let invoke = bind_callback(js, &data, move |[state, _, _]| {
            let signal = js.get(&state, "signal")?;
            js.call(&signal, "throwIfAborted", &[])?;
            let payload = overlay(js, js.get(&state, "input")?, &[("signal", signal)])?;
            js.call(&js.get(&state, "registration")?, "handler", &[payload])
        })?;
        let resolved = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let pending = js.call(&resolved, "then", &[invoke])?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            js.call(&signal, "throwIfAborted", &[])?;
        }
        let watched = js.combine_abort_signals(&[signal])?;
        let raced = race_abort(js, &pending, watched, "tool timed out");
        job.wait_result(raced).await
    }

    fn failed(
        &self,
        registration: &J::Value,
        policy: &J::Value,
        (controller, operation): (&J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.hooks.js;
        let parent = js.get(policy, "parent")?;
        let aborted = || -> JsResult<J, bool> { Ok(js.truthy(&js.get(&parent, "aborted")?)) };
        let status = js.string(if aborted()? { "aborted" } else { "error" });
        let message = if aborted()? {
            "hook cancelled"
        } else if js.truthy(&js.get(&js.get(controller, "signal")?, "aborted")?) {
            "hook timed out"
        } else {
            "hook failed"
        };
        let error = js.new_instance("Error", &[js.string(message)])?;
        self.end(operation, status.clone(), error.clone())?;
        let name = js.get(policy, "name")?;
        if !aborted()? {
            self.log(name.clone(), error.clone())?;
        }
        let reason = js.call(&js.string("hook "), "concat", &[name, js.string(" failed")])?;
        let input = js.record(&[
            ("event", js.get(policy, "event")?),
            (
                "block",
                js.boolean(js.equal(&js.get(registration, "onFailure")?, &js.string("block"))),
            ),
            ("reason", reason),
        ])?;
        let output = self.hooks.api("agentPolicy", &[js.string("hookFailure"), input])?;
        js.record(&[
            ("output", output),
            ("operation", js.undefined()),
            ("failure", js.record(&[("status", status), ("error", error)])?),
        ])
    }
}
