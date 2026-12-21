use super::{
    Js, JsResult, Type,
    callback::CallbackScope,
    promise::{Scope, promise},
};

pub(super) fn drive<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let metadata = js.get(args, "3")?;
    let hook = Hook {
        js,
        options: js.get(args, "1")?,
        signal: js.get(args, "2")?,
        name: js.get_static(&metadata, "name")?,
        cancellation: js.get_static(&metadata, "onCancellation")?,
        pending: js.get(args, "0")?,
        api: js.get(args, "4")?,
        state: js.object()?,
    };
    promise(js, |scope| async move { hook.run(&scope).await })
}

#[derive(Clone)]
struct Hook<J: Js> {
    js: J,
    options: J::Value,
    signal: J::Value,
    name: J::Value,
    cancellation: J::Value,
    pending: J::Value,
    api: J::Value,
    state: J::Value,
}

impl<J: Js> Hook<J> {
    fn invoke(&self, key: &'static str, values: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get_static(&self.api, key)?, &self.js.undefined(), values)
    }

    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let mut lifetime = CallbackScope::new(js);
        // Attach a rejection handler even if cancellation wins before the await effect starts.
        let ignore = js.function(move |_| Ok(js.null()))?;
        let settled = js.call_static(&self.pending, "then", &[ignore.clone(), ignore])?;
        js.set_static(&self.state, "settled", &settled)?;
        let callbacks = js.new_instance("Map", &[])?;
        for name in ["start", "await", "settle", "cancel"] {
            let hook = self.clone();
            let effect = lifetime.function(move |[value, _, _]| hook.effect(name, value))?;
            js.call_static(&callbacks, "set", &[js.string(name), effect])?;
        }
        let errors = js.new_instance("Map", &[])?;
        for name in ["end", "reject"] {
            let hook = self.clone();
            let effect = lifetime.function(move |[value, _, resolve]| hook.error_effect(name, &value, &resolve))?;
            js.call_static(&errors, "set", &[js.string(name), effect])?;
        }
        let rehydrate = lifetime.function(move |[fault, _, _]| {
            let message = js.opt_get_static(&fault, "message")?;
            if js.type_of(&message) == Type::String {
                js.new_instance("RangeError", &[message])
            } else {
                Ok(fault)
            }
        })?;
        let host = self.invoke("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let runtime = self.invoke("requireAgentRuntime", &[])?;
        let request = js.stringify(js.record(&[("name", self.name.clone())])?)?;
        let task = js.call_static(
            &runtime,
            "agentTask",
            &[js.string("turnHook"), request, js.get_static(&host, "sync")?],
        )?;
        let options = js.record(&[
            ("signal", self.signal.clone()),
            ("settleAfterAbort", js.boolean(true)),
            ("opaqueErrors", js.boolean(true)),
            ("errorCallbacks", errors),
            ("rehydrateUnhandledError", rehydrate),
        ])?;
        scope
            .wait_result(self.invoke("runRustTask", &[task, host, options]))
            .await?;
        js.get_static(&self.state, "result")
    }

    fn error_effect(&self, name: &str, value: &J::Value, resolve: &J::Value) -> JsResult<J> {
        if name == "end" {
            self.end(value, resolve)
        } else {
            Err(self.js.throw(self.failure(value, resolve)?))
        }
    }

    fn effect(&self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "start" => self.start(),
            "settle" => js.get_static(&self.state, "settled"),
            "cancel" => self.cancel(&value),
            _ => {
                let hook = self.clone();
                promise(js, |scope| async move {
                    let result = scope.wait_result(Ok(hook.pending)).await?;
                    js.set_static(&hook.state, "result", &result)?;
                    Ok(js.undefined())
                })
            }
        }
    }

    fn start(&self) -> JsResult<J> {
        let js = self.js;
        let port = js.get_static(&self.options, "accounting")?;
        let operation = js.opt_call(
            &port,
            "startOperation",
            &[
                js.string("hook"),
                js.record(&[("data", js.record(&[("name", self.name.clone())])?)])?,
            ],
        )?;
        js.set_static(&self.state, "operation", &operation)?;
        let timeout = js.get_static(&self.options, "hookTimeoutMs")?;
        let teardown = js.get_static(&self.options, "hookTeardownTimeoutMs")?;
        let timeout = if js.is_undefined(&timeout)
            || js.equal(&timeout, &js.string("auto"))
            || js.numeric(&timeout).is_some_and(f64::is_finite)
        {
            timeout
        } else {
            js.string("invalid")
        };
        let teardown = if js.nullish(&teardown) {
            js.number(30_000.0)
        } else if js.type_of(&teardown) == Type::Number {
            teardown
        } else {
            js.string("invalid")
        };
        js.record(&[("timeout", timeout), ("teardown", teardown)])
    }

    fn cancel(&self, deadline: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = if js.truthy(deadline) {
            js.new_instance(
                "DOMException",
                &[
                    js.string("The operation was aborted due to timeout"),
                    js.string("TimeoutError"),
                ],
            )?
        } else {
            js.get_static(&self.signal, "reason")?
        };
        let error = js.construct(
            &js.get_static(&self.api, "StreamAbortError")?,
            std::slice::from_ref(&reason),
        )?;
        js.set_static(&self.state, "cancellationError", &error)?;
        if !js.nullish(&self.cancellation) {
            js.invoke(&self.cancellation, &js.undefined(), &[reason])?;
        }
        js.record(&[("cancelled", js.boolean(true))])
    }

    fn failure(&self, fault: &J::Value, resolve: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.opt_get_static(fault, "cancelled")?) {
            return js.get_static(&self.state, "cancellationError");
        }
        if js.truthy(&js.opt_get_static(fault, "code")?) {
            let current = js.get_static(&self.state, "mapped")?;
            if !js.nullish(&current) {
                return Ok(current);
            }
            let error = self.invoke(
                "codedRuntimeError",
                &[
                    js.get_static(fault, "message")?,
                    js.get_static(fault, "code")?,
                    js.get_static(&self.state, "cancellationError")?,
                ],
            )?;
            js.set_static(&self.state, "mapped", &error)?;
            return Ok(error);
        }
        js.invoke(resolve, &js.undefined(), std::slice::from_ref(fault))
    }

    fn end(&self, input: &J::Value, resolve: &J::Value) -> JsResult<J> {
        let js = self.js;
        let operation = js.get_static(&self.state, "operation")?;
        if js.is_undefined(&operation) {
            return Ok(js.undefined());
        }
        let status = js.get_static(input, "status")?;
        let error = js.get_static(input, "error")?;
        let accounting = js.get_static(&self.options, "accounting")?;
        if js.nullish(&accounting) {
            return Ok(js.undefined());
        }
        let mut args = vec![operation, status];
        if !js.equal(&error, &js.null()) {
            args.push(js.record(&[("error", self.failure(&error, resolve)?)])?);
        }
        js.call_static(&accounting, "endOperation", &args)?;
        Ok(js.undefined())
    }
}
