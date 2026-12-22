use super::{Decision, Js, JsResult, NO_DEADLINE, Type, argument, nullish, promise, runtime::array_from};
use crate::js_glue::promise::{Scope, race_abort};

impl<J: Js> Decision<J> {
    pub(super) fn batch(&self, model: J::Value, inputs: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let driver = self.clone();
        promise(js, |scope| async move {
            driver.evaluate_batch(scope, [model, inputs, options]).await
        })
    }

    async fn evaluate_batch(&self, scope: Scope<J>, [model, inputs, options]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        let concurrency = nullish(js, js.get(&options, "concurrency")?, || js.number(4.0));
        let timeout = nullish(js, js.get(&options, "timeoutMs")?, || js.number(NO_DEADLINE));
        let caller = js.get(&options, "signal")?;
        let context = js.get(&options, "context")?;
        let length = if js.is_array(&inputs)? {
            js.get(&inputs, "length")?
        } else {
            js.null()
        };
        self.policy(
            "batchLimits",
            js.record(&[
                ("concurrency", concurrency.clone()),
                ("timeout", timeout.clone()),
                ("length", length),
            ])?,
        )?;
        if js.truthy(&caller) {
            self.check_abort(&caller)?;
        }
        let driver = self.clone();
        let capture = js.function(move |[input, _, _]| driver.capture_batch_item(input))?;
        let captured = js.call(&js.global_value("Array")?, "from", &[inputs, capture])?;
        let values = js.array(&[])?;
        let data = js.record(&[
            ("model", model),
            ("captured", captured.clone()),
            ("context", context),
            ("values", values.clone()),
        ])?;
        let item = self.method(&data, |driver, data, args| {
            let index = argument(driver.js, args, 0);
            let signal = argument(driver.js, args, 1);
            promise(driver.js, |scope| async move {
                driver.dispatch_batch_item(scope, data, (index, signal)).await
            })
        })?;
        let callbacks = js.new_instance("Map", &[])?;
        js.call(&callbacks, "set", &[js.string("item"), item])?;
        let read_timeout = js.function(move |[item, _, _]| js.get(&item, "timeoutMs"))?;
        let plan = js.record(&[
            ("op", js.string("batch")),
            ("concurrency", concurrency),
            ("timeoutMs", timeout),
            ("items", js.call(&captured, "map", &[read_timeout])?),
        ])?;
        let host = js.record(&[("callbacks", callbacks)])?;
        let cancel = self.normalized_signal(caller)?;
        let result = self
            .await_cancelled(&scope, self.run(plan, host, js.get(&cancel, "signal")?), &cancel)
            .await?;
        self.project_batch(&values, &result)
    }

    fn project_batch(&self, values: &J::Value, result: &J::Value) -> JsResult<J> {
        let js = self.js;
        let project = self.method(values, |driver, values, args| {
            let js = driver.js;
            let item = argument(js, args, 0);
            if js.equal(&js.get(&item, "status")?, &js.string("fulfilled")) {
                let index = js.global_call("String", &[js.get(&item, "value")?])?;
                let value = js.call(&js.global_value("Reflect")?, "get", &[values, index])?;
                driver.freeze(js.record(&[("status", js.string("fulfilled")), ("value", value)])?)
            } else {
                driver.freeze(item)
            }
        })?;
        self.freeze(js.call(result, "map", &[project])?)
    }

    fn capture_batch_item(&self, item: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&item) != Type::Object || js.is_array(&item)? {
            return Err(self.error("Invalid decision batch input", "INVALID_REQUEST"));
        }
        if !js.is_undefined(&js.get(&item, "timeoutMs")?) {
            self.timeout("decision item", js.get(&item, "timeoutMs")?, false)?;
        }
        self.snapshot_input(item, js.undefined())
    }

    async fn dispatch_batch_item(
        &self,
        scope: Scope<J>,
        data: J::Value,
        (index, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let key = js.global_call("String", std::slice::from_ref(&index))?;
        let input = js.call(
            &js.global_value("Reflect")?,
            "get",
            &[js.get(&data, "captured")?, key.clone()],
        )?;
        let signal = if js.is_undefined(&js.get(&input, "signal")?) {
            signal
        } else {
            js.combine_abort_signals(&[signal, js.get(&input, "signal")?])?
        };
        self.check_abort(&signal)?;
        let driver = self.clone();
        let item_signal = signal.clone();
        let item_data = data.clone();
        let work = promise(js, |scope| async move {
            scope.checkpoint().await?;
            driver.check_abort(&item_signal)?;
            let request = driver.bind_input(input, js.record(&[("signal", item_signal)])?)?;
            js.call(
                &js.get(&item_data, "model")?,
                "evaluate",
                &[request, js.get(&item_data, "context")?],
            )
        })?;
        let value = scope.wait_result(self.abortable(work, signal)).await?;
        js.call(
            &js.global_value("Reflect")?,
            "set",
            &[js.get(&data, "values")?, key, value],
        )?;
        Ok(index)
    }

    pub(super) fn abortable(&self, work: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let driver = self.clone();
        promise(js, |scope| async move {
            let cancel = driver.normalized_signal(signal)?;
            let signal = js.get(&cancel, "signal")?;
            if js.truthy(&js.opt_get(&signal, "aborted")?) {
                js.call(&work, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            }
            driver
                .await_cancelled(&scope, race_abort(js, &work, signal, "Decision call aborted"), &cancel)
                .await
        })
    }

    pub(super) fn workflow(&self, model: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.snapshot_input(
            js.record(&[("state", js.string("")), ("questions", js.get(&options, "questions")?)])?,
            js.undefined(),
        )?;
        let questions = js.get(&input, "questions")?;
        let timeout = js.get(&options, "timeoutMs")?;
        let context = js.get(&options, "context")?;
        if !js.is_undefined(&timeout) {
            self.timeout("decision task", timeout.clone(), false)?;
        }
        let data = js.record(&[
            ("questions", questions.clone()),
            ("timeoutMs", timeout),
            ("context", context),
            ("model", model),
        ])?;
        let evaluate = self.method(&data, |driver, data, args| {
            let js = driver.js;
            let state = argument(js, args, 0);
            let call = argument(js, args, 1);
            let mut invocation = argument(js, args, 2);
            if js.is_undefined(&invocation) {
                invocation = js.get(&data, "context")?;
            }
            let input = driver.workflow_input(&data, state, call)?;
            js.call(&js.get(&data, "model")?, "evaluate", &[input, invocation])
        })?;
        let batch = self.method(&data, |driver, data, args| {
            driver.workflow_batch(data, argument(driver.js, args, 0), argument(driver.js, args, 1))
        })?;
        self.freeze(js.record(&[
            ("questions", questions),
            ("evaluate", evaluate),
            ("evaluateBatch", batch),
        ])?)
    }

    fn workflow_batch(&self, data: J::Value, states: J::Value, batch: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.is_array(&states)? || js.numeric(&js.get(&states, "length")?).is_some_and(|len| len > 1024.0) {
            return js.call(
                &js.global_value("Promise")?,
                "reject",
                &[self.model_error("Decision batch accepts at most 1024 states", "INVALID_REQUEST")?],
            );
        }
        let project = self.method(&data, |driver, data, args| {
            driver.workflow_input(&data, argument(driver.js, args, 0), driver.js.undefined())
        })?;
        let inputs = js.call(&states, "map", &[project])?;
        let options = js.object()?;
        let context = js.get(&data, "context")?;
        if !js.is_undefined(&context) {
            js.set(&options, "context", &context)?;
        }
        js.spread(&options, batch)?;
        self.batch(js.get(&data, "model")?, inputs, options)
    }

    fn workflow_input(&self, data: &J::Value, state: J::Value, call: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[("state", state), ("questions", js.get(data, "questions")?)])?;
        let timeout = js.get(data, "timeoutMs")?;
        if !js.is_undefined(&timeout) {
            js.define(&input, "timeoutMs", &timeout)?;
        }
        js.spread(&input, call)?;
        Ok(input)
    }

    pub(super) fn llm_plugin(&self, options: J::Value, make: J::Value, define: J::Value) -> JsResult<J> {
        let js = self.js;
        let adapter = js.invoke(&make, &js.undefined(), std::slice::from_ref(&options))?;
        let routes = array_from(js, js.get(&options, "routes")?)?;
        let data = js.record(&[("routes", routes.clone()), ("adapter", adapter)])?;
        let setup = self.method(&data, |driver, data, args| {
            let js = driver.js;
            js.call(
                &argument(js, args, 0),
                "registerAdapter",
                &[js.get(&data, "routes")?, js.get(&data, "adapter")?],
            )?;
            Ok(js.undefined())
        })?;
        let plugin = js.record(&[("id", js.get(&options, "id")?), ("routes", routes), ("setup", setup)])?;
        js.invoke(&define, &js.undefined(), &[plugin])
    }
}
