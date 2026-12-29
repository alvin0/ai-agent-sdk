use super::{
    Js, JsResult, Type,
    callback::call_void,
    promise::{Scope, promise},
};
use crate::{
    io::bridge::sync_policy::Fault,
    testkit::embedding_case::{self, Check},
};
use std::slice::from_ref;

mod checks;
mod support;

#[derive(Clone)]
struct Case<J: Js> {
    js: J,
    hooks: J::Value,
    config: J::Value,
}

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let args = js.get(&args, "1")?;
    let arg = |key| js.get(&args, key);
    let harness = Case {
        js,
        config: js.get(&hooks, "config")?,
        hooks,
    };
    match operation.as_str() {
        "simpleInputs" => harness.inputs("inputCount", arg("0")?),
        "corpusInputs" => harness.inputs("corpusCount", arg("0")?),
        "probe" => harness.probe(&arg("0")?),
        "createCase" => harness.create(&arg("0")?, [arg("1")?, arg("2")?, arg("3")?]),
        "embeddingOptions" => harness.options(&arg("0")?, arg("1")?),
        "declaredLimits" => harness.limits(&arg("0")?, arg("1")?),
        "declaredConcurrency" => harness.concurrency(&arg("0")?),
        "requiredSpace" => harness.space(&arg("0")?),
        "dispatchBarrier" => harness.dispatch_barrier(&arg("0")?),
        "startRuntime" => {
            let (case, timeouts) = (arg("0")?, arg("1")?);
            promise(js, |scope| async move { harness.start(&scope, &case, &timeouts).await })
        }
        "withRuntime" => {
            let (case, timeouts, task) = (arg("0")?, arg("1")?, arg("2")?);
            promise(js, |scope| async move {
                harness.with_runtime(&scope, (&case, &timeouts), task).await
            })
        }
        "runBatching" => {
            let (fixture, timeouts) = (arg("0")?, arg("1")?);
            promise(
                js,
                |scope| async move { harness.batching(&scope, fixture, timeouts).await },
            )
        }
        "rejectingCase" => {
            let (fixture, timeouts, scenario, expectation) = (arg("0")?, arg("1")?, arg("2")?, arg("3")?);
            promise(js, |scope| async move {
                harness
                    .rejecting(&scope, [fixture, timeouts, scenario, expectation])
                    .await
            })
        }
        _ if operation.starts_with("embedding-") => checks::dispatch(harness, &operation, arg("0")?),
        _ => support::dispatch(harness, &operation, args),
    }
}

impl<J: Js> Case<J> {
    fn protect<T>(&self, result: Result<T, Fault>) -> JsResult<J, T> {
        let js = self.js;
        match result {
            Ok(value) => Ok(value),
            Err(fault) => {
                let ctor = js.get(&self.hooks, "ConformanceAssertionError")?;
                Err(js.throw(js.construct(&ctor, &[js.string(&fault.message)])?))
            }
        }
    }

    fn check(&self, check: Check, condition: bool) -> JsResult<J, ()> {
        self.protect(check.verify(condition))
    }

    fn invoke(&self, hook: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, hook)?, &js.undefined(), args)
    }

    fn effect(&self, receiver: J::Value, method: &'static str, args: Vec<J::Value>) -> JsResult<J> {
        let js = self.js;
        let callback = js.function(move |_| js.call(&receiver, method, &args))?;
        self.invoke("callFixture", &[callback])
    }

    fn inputs(&self, count: &str, label: J::Value) -> JsResult<J> {
        self.invoke(
            "embeddingConformanceInputs",
            &[self.js.get(&self.config, count)?, label],
        )
    }

    fn probe(&self, inputs: &J::Value) -> JsResult<J> {
        let js = self.js;
        let first = js.get(inputs, "0")?;
        if !js.nullish(&first) {
            return Ok(first);
        }
        js.call(
            &js.get(&self.config, "contentSentinel")?,
            "concat",
            &[js.string(" probe")],
        )
    }

    fn create(&self, fixture: &J::Value, [scenario, inputs, purpose]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let purpose = if js.is_undefined(&purpose) {
            js.get(&self.config, "purpose")?
        } else {
            purpose
        };
        let id = js.call(&js.string("embedding-case-"), "concat", from_ref(&scenario))?;
        let route = js.call(&js.string("embedding-route-"), "concat", from_ref(&scenario))?;
        let request = js.record(&[
            ("scenario", scenario),
            ("id", id.clone()),
            ("route", route.clone()),
            ("inputs", inputs),
            ("purpose", purpose),
            ("privateSentinel", js.get(&self.hooks, "failureSentinel")?),
        ])?;
        let case = self.effect(fixture.clone(), "create", vec![request])?;
        self.validate_case(&case, &id, &route)?;
        Ok(case)
    }

    fn validate_case(&self, case: &J::Value, id: &J::Value, route: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.check(Check::Object, !js.nullish(case) && js.type_of(case) == Type::Object)?;
        let identity =
            js.equal(&js.get(case, "route")?, route) && js.equal(&js.get(&js.get(case, "plugin")?, "id")?, id);
        self.check(Check::Identity, identity)?;
        let routes = || js.get(&js.get(case, "plugin")?, "routes");
        let valid_route = self.count(&routes()?, "length", 1.0)? && js.equal(&js.get(&routes()?, "0")?, route);
        self.check(Check::Route, valid_route)?;
        self.check(Check::Model, self.nonempty_string(case, "model")?)?;
        let snapshot = self.snapshot(case)?;
        self.check(
            Check::Inert,
            self.count(&snapshot, "setupCalls", 0.0)?
                && self.count(&snapshot, "cleanupCalls", 0.0)?
                && self.count(&js.get(&snapshot, "dispatches")?, "length", 0.0)?,
        )
    }

    fn options(&self, case: &J::Value, overrides: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.record(&[("provider", js.get(case, "route")?), ("model", js.get(case, "model")?)])?;
        for key in ["dimensions", "concurrency", "batchLimits"] {
            if !js.is_undefined(&js.get(case, key)?) {
                js.define(&options, key, &js.get(case, key)?)?;
            }
        }
        js.spread(&options, overrides)?;
        Ok(options)
    }

    fn limits(&self, case: &J::Value, input_count: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = js.get(case, "batchLimits")?;
        let keys = ["maxItems", "maxTokens", "maxBytes"];
        self.check(
            Check::Limits,
            !js.is_undefined(&limits)
                && keys.iter().try_fold(true, |defined, key| {
                    Ok::<_, J::Error>(defined && !js.is_undefined(&js.get(&limits, key)?))
                })?,
        )?;
        let items = js.get(&limits, "maxItems")?;
        let items_number = js.global_call("Number", from_ref(&items))?;
        let count_number = js.global_call("Number", from_ref(&input_count))?;
        let items_label = self.string(js.get(&limits, "maxItems")?)?;
        let count_label = self.string(input_count)?;
        self.protect(embedding_case::batch_limit(
            js.numeric(&items_number).unwrap_or(f64::NAN),
            js.numeric(&count_number).unwrap_or(f64::NAN),
            &items_label,
            &count_label,
        ))?;
        js.record(&[
            ("maxItems", js.get(&limits, "maxItems")?),
            ("maxTokens", js.get(&limits, "maxTokens")?),
            ("maxBytes", js.get(&limits, "maxBytes")?),
        ])
    }

    fn concurrency(&self, case: &J::Value) -> JsResult<J> {
        let value = self.js.get(case, "concurrency")?;
        self.protect(embedding_case::concurrency(self.js.numeric(&value)))?;
        Ok(value)
    }

    fn space(&self, case: &J::Value) -> JsResult<J> {
        let js = self.js;
        let space = js.get(case, "incompatibleSpace")?;
        self.check(
            Check::Space,
            !js.is_undefined(&space) && !self.string(space.clone())?.is_empty(),
        )?;
        Ok(space)
    }

    fn dispatch_barrier(&self, case: &J::Value) -> JsResult<J> {
        let js = self.js;
        let control = js.get(case, "control")?;
        let effect = js.function(move |_| js.opt_call(&control, "waitForDispatch", &[]))?;
        let barrier = self.invoke("callFixture", &[effect])?;
        self.check(Check::Dispatch, !js.is_undefined(&barrier))?;
        Ok(barrier)
    }

    fn snapshot(&self, case: &J::Value) -> JsResult<J> {
        self.effect(self.js.get(case, "control")?, "snapshot", Vec::new())
    }

    fn count(&self, target: &J::Value, field: &str, expected: f64) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.numeric(&js.get(target, field)?) == Some(expected))
    }

    fn nonempty_string(&self, target: &J::Value, field: &str) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.type_of(&js.get(target, field)?) == Type::String
            && js
                .numeric(&js.get(&js.get(target, field)?, "length")?)
                .is_some_and(|len| len > 0.0))
    }

    fn string(&self, value: J::Value) -> JsResult<J, String> {
        let js = self.js;
        Ok(js.text(&js.global_call("String", &[value])?).unwrap_or_default())
    }

    async fn start(&self, scope: &Scope<J>, case: &J::Value, timeouts: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.record(&[
            ("providers", js.array(&[js.get(case, "plugin")?])?),
            ("startupTimeoutMs", js.get(timeouts, "startupTimeoutMs")?),
            ("closeTimeoutMs", js.get(timeouts, "closeTimeoutMs")?),
        ])?;
        let runtime = scope.wait_result(self.invoke("createAgentRuntime", &[options])).await?;
        self.check(Check::Setup, self.count(&self.snapshot(case)?, "setupCalls", 1.0)?)?;
        Ok(runtime)
    }

    async fn run<T>(
        &self,
        scope: &Scope<J>,
        (case, timeouts): (&J::Value, &J::Value),
        task: impl AsyncFnOnce(&J::Value) -> JsResult<J, T>,
    ) -> JsResult<J, T> {
        let js = self.js;
        let runtime = self.start(scope, case, timeouts).await?;
        let value = embedding_case::run_and_close(&runtime, task, async |runtime| {
            call_void(js, scope, "testkit.embedding.closeRuntime", || {
                js.call(runtime, "close", &[])
            })
            .await
        })
        .await?;
        self.check(Check::Cleanup, self.count(&self.snapshot(case)?, "cleanupCalls", 1.0)?)?;
        Ok(value)
    }

    async fn with_runtime(&self, scope: &Scope<J>, case: (&J::Value, &J::Value), task: J::Value) -> JsResult<J> {
        let js = self.js;
        self.run(scope, case, async |runtime| {
            call_void(js, scope, "testkit.embedding.runCase", || {
                js.invoke(&task, &js.undefined(), from_ref(runtime))
            })
            .await
        })
        .await?;
        Ok(js.undefined())
    }

    fn freeze(&self, record: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Object")?, "freeze", &[record])
    }
}

impl<J: Js> Case<J> {
    fn embed(&self, runtime: &J::Value, case: &J::Value, inputs: J::Value) -> JsResult<J> {
        let js = self.js;
        let model = js.call(runtime, "embeddingModel", &[self.options(case, js.undefined())?])?;
        let request = js.record(&[("values", inputs), ("purpose", js.get(&self.config, "purpose")?)])?;
        js.call(&model, "embedMany", &[request])
    }

    async fn batching(&self, scope: &Scope<J>, fixture: J::Value, timeouts: J::Value) -> JsResult<J> {
        let js = self.js;
        let inputs = self.inputs("corpusCount", js.string("corpus"))?;
        let case = self.create(
            &fixture,
            [js.string("embedding-batch-limits"), inputs.clone(), js.undefined()],
        )?;
        let count = js.get(&inputs, "length")?;
        let limits = self.limits(&case, count.clone())?;
        let concurrency = self.concurrency(&case)?;
        let snapshot = self
            .run(scope, (&case, &timeouts), async |runtime| {
                let result = self.embed(runtime, &case, inputs.clone())?;
                let timed = self.invoke("within", &[result, js.get(&timeouts, "caseTimeoutMs")?]);
                let result = scope.wait_result(timed).await?;
                let vectors = js.get(&js.get(&result, "embeddings")?, "length")?;
                self.protect(embedding_case::batch_size(
                    js.numeric(&vectors).unwrap_or(f64::NAN),
                    js.numeric(&count).unwrap_or(f64::NAN),
                ))?;
                self.snapshot(&case)
            })
            .await?;
        if js.is_undefined(&snapshot) {
            return Err(js.error("Error", "dependent conformance case failed"));
        }
        let encoder = js.new_instance("TextEncoder", &[])?;
        let mut corpus_bytes = 0.0;
        for input in js.elements(&inputs)? {
            let bytes = js.call(&encoder, "encode", &[input])?;
            corpus_bytes += js.numeric(&js.get(&bytes, "byteLength")?).unwrap_or_default();
        }
        self.freeze(js.record(&[
            ("limits", limits),
            ("concurrency", concurrency),
            ("inputs", inputs),
            ("snapshot", snapshot),
            ("corpusBytes", js.number(corpus_bytes)),
        ])?)
    }

    async fn rejecting(
        &self,
        scope: &Scope<J>,
        [fixture, timeouts, scenario, expectation]: [J::Value; 4],
    ) -> JsResult<J> {
        let js = self.js;
        let allowed = js.get(&expectation, "allowed")?;
        let label = js.get(&expectation, "label")?;
        let inputs = self.inputs("inputCount", scenario.clone())?;
        let case = self.create(&fixture, [scenario.clone(), inputs.clone(), js.undefined()])?;
        self.run(scope, (&case, &timeouts), async |runtime| {
            let result = self.embed(runtime, &case, inputs)?;
            let failure = self
                .outcome(
                    scope,
                    (result, js.get(&timeouts, "caseTimeoutMs")?),
                    Some(label.clone()),
                )
                .await?;
            self.check_rejection(&case, [scenario, allowed, label, failure])
        })
        .await?;
        Ok(js.undefined())
    }

    fn check_rejection(&self, case: &J::Value, [scenario, allowed, label, failure]: [J::Value; 4]) -> JsResult<J, ()> {
        let js = self.js;
        let code = support::property(js, &failure, "code")?;
        let admitted = self.effect(allowed, "has", vec![code.clone()])?;
        let code_value = self.string(code.clone())?;
        let label = self.string(label)?;
        let scenario = self.string(scenario)?;
        self.protect(embedding_case::fault(
            js.truthy(&admitted),
            &format!("{label} was reported as \"{code_value}\", outside the embedding fault taxonomy"),
        ))?;
        let expected = js.get(case, "expectedFailureCode")?;
        let has_expected = js.type_of(&expected) == Type::String && js.truthy(&expected);
        self.protect(embedding_case::fault(
            has_expected,
            &format!("the \"{scenario}\" fixture declared no expected failure code"),
        ))?;
        self.protect(embedding_case::fault(
            js.equal(&expected, &code),
            &format!(
                "{label} reported \"{code_value}\" where the fixture expects \"{}\"",
                self.string(expected)?
            ),
        ))?;
        let message = self.string(support::property(js, &failure, "message")?)?;
        let sentinel = self.string(js.get(&self.hooks, "failureSentinel")?)?;
        self.protect(crate::testkit::embedding_evidence::failure(&message, &sentinel))
    }
}
