use super::{Decision, Js, JsResult, NO_DEADLINE, Scope, argument, nullish, promise};
use crate::{
    decision::{JsStream, Outcome},
    js_glue::sync_policy,
};

impl<J: Js> Decision<J> {
    pub(super) fn llm_stream(&self, call: &J::Value, captured: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let driver = self.clone();
        let call = call.clone();
        promise(js, |scope| async move {
            driver.run_llm_stream(scope, &call, (captured, context)).await
        })
    }

    async fn run_llm_stream(
        &self,
        scope: Scope<J>,
        call: &J::Value,
        (captured, context): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let driver = self;
        let controller = js.new_instance("AbortController", &[])?;
        let input = js.get(&captured, "input")?;
        let generation = js.get(&captured, "generation")?;
        let data = js.record(&[
            ("controller", controller.clone()),
            ("context", context),
            ("generation", generation.clone()),
            ("prepared", js.get(call, "prepared")?),
        ])?;
        let questions = js.get(&input, "questions")?;
        let plan = js.record(&[
            ("op", js.string("llmBatched")),
            ("config", js.get(&js.get(call, "state")?, "config")?),
            ("questions", questions.clone()),
            ("model", js.get(&generation, "model")?),
            (
                "timeoutMs",
                nullish(js, js.get(&input, "timeoutMs")?, || js.number(NO_DEADLINE)),
            ),
        ])?;
        js.define(&data, "plan", &js.stringify(plan.clone())?)?;
        let callbacks = js.new_instance("Map", &[])?;
        let consume = driver.method(&data, |driver, data, args| {
            let signal = argument(driver.js, args, 1);
            promise(driver.js, |scope| async move {
                driver.consume_stream(scope, &data, signal).await
            })
        })?;
        js.call(&callbacks, "set", &[js.string("consume"), consume])?;
        let host = js.record(&[("callbacks", callbacks)])?;
        let cancel = driver.normalized_signal(js.get(&input, "signal")?)?;
        let result = driver
            .await_cancelled(&scope, driver.run(plan, host, js.get(&cancel, "signal")?), &cancel)
            .await;
        let result = result.and_then(|value| driver.adopt_result(value, questions, js.undefined()));
        if !js.truthy(&js.get(&data, "closed")?) {
            js.call(&controller, "abort", &[])?;
            let cleanup = js
                .opt_call(&js.get(&data, "iterator")?, "return", &[])
                .and_then(|value| {
                    let pending = js.call(&js.global_value("Promise")?, "resolve", &[value])?;
                    js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
                });
            if let Err(error) = cleanup {
                let _ = js.caught(error);
            }
        }
        result
    }

    async fn consume_stream(&self, scope: Scope<J>, data: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let controller = js.get(data, "controller")?;
        self.forward_abort(&signal, &controller)?;
        let signal = js.get(&controller, "signal")?;
        self.check_abort(&signal)?;
        let iterator = self.open_stream(data, &signal)?;
        let plan = js.text(&js.get(data, "plan")?).unwrap_or_default();
        let syntax = |error: serde_json::Error| js.error("SyntaxError", &error.to_string());
        let mut output = JsStream::new(&plan).map_err(syntax)?;
        let result: Outcome = loop {
            self.check_abort(&signal)?;
            let item = scope.wait_result(js.call_static(&iterator, "next", &[])).await?;
            self.check_abort(&signal)?;
            if js.truthy(&js.get_static(&item, "done")?) {
                js.set(data, "closed", &js.boolean(true))?;
                break output.finish();
            }
            let chunk = self.snapshot_chunk(js.get_static(&item, "value")?)?;
            let text = js.text(&js.stringify(chunk)?).unwrap_or_default();
            match output.push(&text).map_err(syntax)? {
                Ok(true) => {}
                Ok(false) => break output.finish(),
                Err(error) => break Err(error),
            }
        };
        sync_policy::decode(js, serde_json::to_value(result).map_err(syntax)?)
    }

    fn open_stream(&self, data: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let generation = js.object()?;
        js.spread(&generation, js.get(data, "generation")?)?;
        js.set(&generation, "signal", signal)?;
        let stream = js.call(
            &js.get(data, "prepared")?,
            "stream",
            &[generation, js.get(data, "context")?],
        )?;
        let symbol = js.get_static(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call_static(&js.global_value("Reflect")?, "get", &[stream.clone(), symbol])?;
        let iterator = js.invoke(&method, &stream, &[])?;
        js.set(data, "iterator", &iterator)?;
        Ok(iterator)
    }

    fn snapshot_chunk(&self, chunk: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.equal(&js.get(&chunk, "type")?, &js.string("usage")) {
            return Ok(chunk);
        }
        let usage = self
            .snapshot_json(js.get(&chunk, "usage")?, js.undefined())
            .map_err(|error| {
                let _ = js.caught(error);
                self.error("Invalid LLM decision usage", "MALFORMED_RESPONSE")
            })?;
        js.record(&[("type", js.string("usage")), ("usage", usage)])
    }
}
