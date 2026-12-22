use super::Case;
use crate::js_glue::{
    Js, JsResult, Type,
    callback::{CallbackScope, call_value},
    promise::{Scope, promise},
};
use crate::testkit::embedding_case;

mod cache;
mod lifecycle;
mod mapping;
mod observation;

pub(super) fn dispatch<J: Js>(case: Case<J>, operation: &str, context: J::Value) -> JsResult<J> {
    let js = case.js;
    let name = operation
        .strip_prefix("embedding-")
        .ok_or_else(|| js.error("TypeError", "Unknown embedding check"))?
        .to_owned();
    promise(js, |scope| async move {
        let check = js.get(&context, "check")?;
        let mut callbacks = CallbackScope::new(js);
        let label = name.clone();
        let task = callbacks.function(move |_| {
            let check = Harness {
                case: case.clone(),
                fixture: js.get(&context, "fixture")?,
                timeouts: js.get(&context, "timeouts")?,
                budget: js.get(&context, "budget")?,
                context: context.clone(),
            };
            let label = label.clone();
            promise(js, |scope| async move {
                check.run(&scope, &label).await?;
                Ok(js.undefined())
            })
        })?;
        call_value(js, &scope, "testkit.embedding.check", || {
            js.invoke(
                &check,
                &js.undefined(),
                &[js.string(&format!("embedding-{name}")), task],
            )
        })
        .await?;
        Ok(js.undefined())
    })
}

struct Harness<J: Js> {
    case: Case<J>,
    context: J::Value,
    fixture: J::Value,
    timeouts: J::Value,
    budget: J::Value,
}

impl<J: Js> Harness<J> {
    async fn run(&self, scope: &Scope<J>, check: &str) -> JsResult<J, ()> {
        match check {
            "abort-stops-unsent" => self.abort(scope).await,
            "close-covers-operation" => self.close(scope).await,
            "retry-no-resend" => self.retry(scope, false).await,
            "timeout-dispatch-unknown" => self.retry(scope, true).await,
            "cache-key-composition" => self.cache(scope).await,
            "space-guard" => self.space(scope, false).await,
            "no-model-fallback" => self.space(scope, true).await,
            "plugin-generation-only" => self.generation_only(scope).await,
            "plugin-embedding-only" => self.embedding_only(scope).await,
            "usage-honesty" => self.usage(scope).await,
            "trace-privacy" => self.privacy(scope).await,
            _ => self.mapping_or_batching(scope, check).await,
        }
    }

    async fn mapping_or_batching(&self, scope: &Scope<J>, check: &str) -> JsResult<J, ()> {
        match check {
            "mapping-index-faithful" => self.mapping(scope).await,
            "mapping-invalid-rejected" => self.rejected_mapping(scope, false).await,
            "vector-validation" => self.rejected_mapping(scope, true).await,
            "batch-limits-respected" => self.batch_limits(scope).await,
            "batch-memory-bounded" => self.batch_memory(),
            _ => Err(self.case.js.error("TypeError", "Unknown embedding check")),
        }
    }

    fn prepare(&self, label: &str, scenario: &str, corpus: bool) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.case.js;
        let count = if corpus { "corpusCount" } else { "inputCount" };
        let inputs = self.case.inputs(count, js.string(label))?;
        let candidate = self
            .case
            .create(&self.fixture, [js.string(scenario), inputs.clone(), js.undefined()])?;
        Ok((inputs, candidate))
    }

    fn ensure(&self, condition: bool, detail: &str) -> JsResult<J, ()> {
        self.case.protect(embedding_case::fault(condition, detail))
    }

    fn number(&self, value: &J::Value, key: &str) -> JsResult<J, f64> {
        let js = self.case.js;
        Ok(js.numeric(&js.get(value, key)?).unwrap_or(f64::NAN))
    }

    fn required(&self, value: J::Value) -> JsResult<J> {
        let js = self.case.js;
        if js.is_undefined(&value) {
            Err(js.error("Error", "dependent conformance case failed"))
        } else {
            Ok(value)
        }
    }

    fn embed(
        &self,
        (runtime, candidate): (&J::Value, &J::Value),
        overrides: J::Value,
        (key, input, purpose, signal): (&str, J::Value, &str, Option<J::Value>),
    ) -> JsResult<J> {
        let js = self.case.js;
        let model = js.call(runtime, "embeddingModel", &[self.case.options(candidate, overrides)?])?;
        let request = js.record(&[(key, input), ("purpose", js.get(&self.case.config, purpose)?)])?;
        if let Some(signal) = signal {
            js.define(&request, "signal", &signal)?;
        }
        let method = if key == "value" { "embed" } else { "embedMany" };
        js.call(&model, method, &[request])
    }

    async fn timed(&self, scope: &Scope<J>, value: J::Value) -> JsResult<J> {
        scope
            .wait_result(self.case.invoke("within", &[value, self.budget.clone()]))
            .await
    }

    async fn outcome(&self, scope: &Scope<J>, value: J::Value, what: Option<&str>) -> JsResult<J> {
        self.case
            .outcome(
                scope,
                (value, self.budget.clone()),
                what.map(|label| self.case.js.string(label)),
            )
            .await
    }

    async fn close_runtime(&self, scope: &Scope<J>, runtime: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.case.js;
        let deadline = self.number(&self.timeouts, "closeTimeoutMs")? + js.numeric(&self.budget).unwrap_or(f64::NAN);
        let first = call_value(js, scope, "testkit.embedding.closeRuntime", || {
            self.case
                .invoke("within", &[js.call(runtime, "close", &[])?, js.number(deadline)])
        })
        .await?;
        let again = call_value(js, scope, "testkit.embedding.closeRuntime", || {
            js.call(runtime, "close", &[])
        })
        .await?;
        Ok((first, again))
    }

    fn code(&self, error: J::Value) -> JsResult<J, String> {
        let code = super::support::property(self.case.js, &error, "code")?;
        self.case.string(code)
    }

    fn count(&self, value: &J::Value) -> JsResult<J, f64> {
        self.number(value, "length")
    }

    fn dispatches(&self, candidate: &J::Value) -> JsResult<J> {
        self.case.js.get(&self.case.snapshot(candidate)?, "dispatches")
    }

    fn accounted(&self, usage: &J::Value, count: f64) -> JsResult<J, ()> {
        let total = self.number(usage, "inputsFromCache")? + self.number(usage, "inputsFromProvider")?;
        self.ensure(
            total == count,
            &format!(
                "usage accounts for {total} inputs in a call of {count}; cache and provider counts must sum to the call"
            ),
        )
    }

    fn same_vector(&self, actual: J::Value, expected: J::Value) -> JsResult<J> {
        let pair = self.case.js.array(&[actual, expected])?;
        self.case
            .invoke("policy", &[self.case.js.string("testkit.sameVector"), pair])
    }

    fn valid_string(&self, value: &J::Value) -> bool {
        let js = self.case.js;
        js.type_of(value) == Type::String && js.truthy(value)
    }
}
