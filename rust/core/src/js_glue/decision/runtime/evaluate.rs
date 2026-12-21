use super::{Decision, Js, JsResult, argument, array_from, promise};
use crate::js_glue::promise::Scope;

impl<J: Js> Decision<J> {
    pub(super) fn decision_model(&self, runtime: J::Value, target: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[
            (
                "provider",
                self.identifier(js.get(&target, "provider")?, "Provider route")?,
            ),
            ("model", self.identifier(js.get(&target, "model")?, "Model id")?),
            ("runtime", runtime),
        ])?;
        let evaluate = self.method(&state, |driver, target, args| {
            let js = driver.js;
            let input = argument(js, args, 0);
            let context = argument(js, args, 1);
            promise(js, |scope| async move {
                driver.evaluate_runtime(scope, target, (input, context)).await
            })
        })?;
        self.freeze(js.record(&[("evaluate", evaluate)])?)
    }

    async fn evaluate_runtime(
        &self,
        scope: Scope<J>,
        target: J::Value,
        (input, context): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let state = js.get(&target, "runtime")?;
        let context = if js.is_undefined(&context) {
            js.get(&state, "context")?
        } else {
            context
        };
        self.assert_open(&state)?;
        let provider = js.get(&target, "provider")?;
        let model = js.get(&target, "model")?;
        let routes = js.get(&state, "routes")?;
        let route = self.policy(
            "routeLookup",
            js.record(&[
                ("provider", provider.clone()),
                ("registered", array_from(js, js.call(&routes, "keys", &[])?)?),
            ])?,
        )?;
        let registration = js.call(&routes, "get", &[route])?;
        let mut timeout = js.get(&input, "timeoutMs")?;
        if js.nullish(&timeout) {
            timeout = js.get(&state, "timeout")?;
        }
        self.timeout("decision", timeout.clone(), true)?;
        let source = self.runtime_signal(&state, &input)?;
        self.check_abort(&source)?;
        let controller = js.new_instance("AbortController", &[])?;
        let initial = self.bind_input(
            input,
            js.record(&[
                ("signal", js.get(&controller, "signal")?),
                ("timeoutMs", timeout.clone()),
            ])?,
        )?;
        let data = js.record(&[
            ("provider", provider.clone()),
            ("model", model.clone()),
            ("adapter", js.get(&registration, "adapter")?),
            ("controller", controller),
            ("initial", initial),
            ("context", context),
        ])?;
        let callbacks = self.runtime_callbacks(&data)?;
        let plan = js.record(&[
            ("op", js.string("evaluate")),
            ("provider", provider),
            ("model", model),
            ("timeoutMs", timeout),
            ("policy", js.get(&registration, "retryPolicy")?),
        ])?;
        let host = js.record(&[("callbacks", callbacks)])?;
        let cancel = self.normalized_signal(source)?;
        let pending = self.run(plan, host, js.get(&cancel, "signal")?);
        self.await_cancelled(&scope, pending, &cancel).await?;
        js.get(&data, "result")
    }

    fn runtime_signal(&self, state: &J::Value, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut signals = vec![js.get(&js.get(state, "root")?, "signal")?];
        if !js.is_undefined(&js.get(input, "signal")?) {
            signals.push(js.get(input, "signal")?);
        }
        js.combine_abort_signals(&signals)
    }

    fn runtime_callbacks(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        for name in ["prepare", "evaluate", "retry", "random"] {
            let effect = self.method(data, move |driver, data, args| driver.runtime_effect(name, data, args))?;
            js.call(&callbacks, "set", &[js.string(name), effect])?;
        }
        Ok(callbacks)
    }

    fn runtime_effect(&self, name: &'static str, data: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let value = argument(js, args, 0);
        let effect_signal = argument(js, args, 1);
        match name {
            "retry" => js.opt_call(&js.get(&data, "context")?, "recordProviderRetry", &[value]),
            "random" => js.call(&js.global_value("Math")?, "random", &[]),
            _ => {
                let driver = self.clone();
                promise(js, |scope| async move {
                    driver
                        .call_runtime_effect(&scope, &data, (name, value, &effect_signal))
                        .await
                })
            }
        }
    }

    async fn call_runtime_effect(
        &self,
        scope: &Scope<J>,
        data: &J::Value,
        (name, value, effect_signal): (&str, J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let controller = js.get(data, "controller")?;
        self.forward_abort(effect_signal, &controller)?;
        let signal = js.get(&controller, "signal")?;
        if name == "prepare" {
            self.prepare_runtime(scope, data, signal).await
        } else {
            self.dispatch_runtime(scope, data, (value, &signal)).await
        }
    }

    async fn prepare_runtime(&self, scope: &Scope<J>, data: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let args = [
            js.get(data, "provider")?,
            js.get(data, "model")?,
            signal,
            js.get(data, "context")?,
        ];
        let prepared = scope
            .wait_result(js.call(&js.get(data, "adapter")?, "prepareDecisionCall", &args))
            .await?;
        js.set(data, "prepared", &prepared)?;
        self.snapshot_model(js.get(&prepared, "model")?)
    }

    async fn dispatch_runtime(
        &self,
        scope: &Scope<J>,
        data: &J::Value,
        (info, signal): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let mut request = js.get(data, "request")?;
        if js.nullish(&request) {
            let input = self.snapshot_input(js.get(data, "initial")?, js.get(&info, "capabilities")?)?;
            request = self.bind_input(
                input,
                js.record(&[
                    ("provider", js.get(data, "provider")?),
                    ("model", js.get(data, "model")?),
                ])?,
            )?;
            js.set(data, "request", &request)?;
        }
        let result = scope
            .wait_result(js.call(
                &js.get(data, "prepared")?,
                "evaluate",
                &[request.clone(), js.get(data, "context")?],
            ))
            .await?;
        self.check_abort(signal)?;
        js.set(
            data,
            "result",
            &self.validate_result(result, js.get(&request, "questions")?, (js.undefined(), true))?,
        )?;
        Ok(js.null())
    }
}
