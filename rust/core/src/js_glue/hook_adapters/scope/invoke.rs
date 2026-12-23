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
        let name = js.get_static(policy, "name")?;
        let operation = if js.truthy(&js.get_static(registration, "async")?) {
            js.undefined()
        } else {
            self.start(name)?
        };
        let controller = js.new_instance("AbortController", &[])?;
        let result = self
            .invoke_with_deadline(job, registration, (input, policy, &controller))
            .await;
        match result {
            Ok(output) => js.record_static(&[("output", output), ("operation", operation)]),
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
        let timer = self.schedule(controller, js.get_static(policy, "name")?, &timeout)?;
        let result = async {
            let signal =
                js.combine_abort_signals(&[js.get_static(policy, "parent")?, js.get_static(controller, "signal")?])?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            let value = self.handler(job, registration, (input, signal)).await?;
            let async_hook = js.equal(&js.get_static(registration, "async")?, &js.boolean(true));
            values::validate(&self.hooks, js.get_static(policy, "event")?, value, async_hook)
        }
        .await;
        js.clear_timer(timer)?;
        result
    }

    fn timeout(&self, registration: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let value = js.get_static(registration, "timeoutMs")?;
        let facts = js.record_static(&[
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
        let message = js.call_static(
            &js.string("hook "),
            "concat",
            &[name, js.string(" timed out after "), timeout.clone(), js.string("ms")],
        )?;
        let error = js.new_instance("Error", &[message])?;
        let data = js.record_static(&[("controller", controller.clone()), ("error", error)])?;
        let expire = bind_callback(js, &data, move |[state, _, _]| {
            js.call_static(
                &js.get_static(&state, "controller")?,
                "abort",
                &[js.get_static(&state, "error")?],
            )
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
        let data = js.record_static(&[
            ("registration", registration.clone()),
            ("input", input),
            ("signal", signal.clone()),
        ])?;
        let invoke = bind_callback(js, &data, move |[state, _, _]| {
            let signal = js.get_static(&state, "signal")?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            let payload = overlay(js, js.get_static(&state, "input")?, &[("signal", signal)])?;
            js.call_static(&js.get_static(&state, "registration")?, "handler", &[payload])
        })?;
        let resolved = js.call_static(&js.global_value("Promise")?, "resolve", &[])?;
        let pending = js.call_static(&resolved, "then", &[invoke])?;
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            js.call_static(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            js.call_static(&signal, "throwIfAborted", &[])?;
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
        let parent = js.get_static(policy, "parent")?;
        let aborted = || -> JsResult<J, bool> { Ok(js.truthy(&js.get_static(&parent, "aborted")?)) };
        let status = js.string(if aborted()? { "aborted" } else { "error" });
        let message = if aborted()? {
            "hook cancelled"
        } else if js.truthy(&js.get_static(&js.get_static(controller, "signal")?, "aborted")?) {
            "hook timed out"
        } else {
            "hook failed"
        };
        let error = js.new_instance("Error", &[js.string(message)])?;
        self.end(operation, status.clone(), error.clone())?;
        let name = js.get_static(policy, "name")?;
        if !aborted()? {
            self.log(name.clone(), error.clone())?;
        }
        let reason = js.call_static(&js.string("hook "), "concat", &[name, js.string(" failed")])?;
        let input = js.record_static(&[
            ("event", js.get_static(policy, "event")?),
            (
                "block",
                js.boolean(js.equal(&js.get_static(registration, "onFailure")?, &js.string("block"))),
            ),
            ("reason", reason),
        ])?;
        let output = self.hooks.api("agentPolicy", &[js.string("hookFailure"), input])?;
        js.record_static(&[
            ("output", output),
            ("operation", js.undefined()),
            ("failure", js.record_static(&[("status", status), ("error", error)])?),
        ])
    }
}
