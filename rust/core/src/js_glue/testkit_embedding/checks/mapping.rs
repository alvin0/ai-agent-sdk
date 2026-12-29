use super::{Harness, Js, JsResult, Scope};
use crate::testkit::embedding_checks;
use crate::testkit::embedding_evidence;

impl<J: Js> Harness<J> {
    pub(super) async fn mapping(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("reordered", "embedding-reordered-response", false)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let result = self
                    .timed(scope, self.case.embed(runtime, &candidate, inputs.clone())?)
                    .await?;
                let vectors = js.get(&result, "embeddings")?;
                let expected_count = self.count(&inputs)?;
                let actual_count = self.count(&vectors)?;
                self.case
                    .protect(embedding_evidence::reordered(actual_count, expected_count))?;
                self.ensure(
                    js.is_undefined(&js.get(&js.get(&result, "profile")?, "postProcessing")?),
                    "embedding-reordered-response must declare no post-processing, \
                 otherwise vector fidelity is unobservable",
                )?;
                let produced = self
                    .case
                    .effect(js.get(&candidate, "control")?, "providerVectors", Vec::new())?;
                self.case.protect(embedding_checks::mapped_vector_count(
                    self.number(&produced, "size")?,
                    expected_count,
                ))?;
                for (index, actual) in js.elements(&vectors)?.into_iter().enumerate() {
                    let position = js.global_call("Number", &[js.string(&index.to_string())])?;
                    let expected = js.call(&produced, "get", &[position])?;
                    self.ensure(
                        !js.is_undefined(&expected),
                        &format!("fixture recorded no provider vector for input {index}"),
                    )?;
                    self.ensure(
                        !js.is_undefined(&actual),
                        &format!("no vector was published for input {index}"),
                    )?;
                    let equal = self.same_vector(actual, expected)?;
                    self.ensure(
                        js.truthy(&equal),
                        &format!(
                            "the vector published at input {index} is not the vector the provider \
                              returned for that index"
                        ),
                    )?;
                }
                self.accounted(&js.get(&result, "usage")?, expected_count)
            })
            .await
    }

    pub(super) async fn rejected_mapping(&self, scope: &Scope<J>, vector: bool) -> JsResult<J, ()> {
        let js = self.case.js;
        let (scenario, allowed, label) = if vector {
            (
                "embedding-invalid-vector",
                "vectorCodes",
                "a response carrying an unusable vector",
            )
        } else {
            (
                "embedding-invalid-index",
                "mappingCodes",
                "a response whose vector indexes are not a valid permutation",
            )
        };
        let expectation = js.record(&[
            ("allowed", js.get(&self.case.hooks, allowed)?),
            ("label", js.string(label)),
        ])?;
        self.case
            .rejecting(
                scope,
                [
                    self.fixture.clone(),
                    self.timeouts.clone(),
                    js.string(scenario),
                    expectation,
                ],
            )
            .await?;
        Ok(())
    }

    pub(super) async fn batch_limits(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let evidence = self
            .case
            .batching(scope, self.fixture.clone(), self.timeouts.clone())
            .await?;
        js.set(&self.context, "batching", &evidence)?;
        let limits = js.get(&evidence, "limits")?;
        let inputs = js.get(&evidence, "inputs")?;
        let snapshot = js.get(&evidence, "snapshot")?;
        let dispatches = js.get(&snapshot, "dispatches")?;
        let (success, _owner) =
            js.scoped_function(move |[row, _, _]| Ok(js.boolean(!js.truthy(&js.get(&row, "failed")?))))?;
        let succeeded = js.call(&dispatches, "filter", &[success])?;
        self.case
            .protect(embedding_evidence::batches(self.count(&succeeded)?))?;
        let mut seen = Vec::new();
        for row in js.elements(&succeeded)? {
            let indexes = js.get(&row, "itemIndexes")?;
            let size = self.count(&indexes)?;
            let max_items = self.number(&limits, "maxItems")?;
            let measure = self.case.protect(embedding_evidence::batch(size, max_items))?;
            let indexes = js.elements(&indexes)?;
            if measure {
                self.batch_payload(&inputs, &indexes, &limits)?;
            }
            seen.extend(indexes);
        }
        let count = self.count(&inputs)?;
        let seen_numbers = seen
            .iter()
            .map(|value| js.numeric(value).unwrap_or(f64::NAN))
            .collect::<Vec<_>>();
        self.case
            .protect(embedding_checks::batch_placements(&seen_numbers, count))
    }

    fn batch_payload(&self, inputs: &J::Value, indexes: &[J::Value], limits: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let sizes = indexes
            .iter()
            .map(|index| {
                let key = self.case.string(index.clone())?;
                Ok(js.utf8_bytes(&js.get(inputs, &key)?).unwrap_or_default())
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        self.case.protect(embedding_evidence::payload(
            &sizes,
            self.number(limits, "maxTokens")?,
            self.number(limits, "maxBytes")?,
        ))
    }

    pub(super) fn batch_memory(&self) -> JsResult<J, ()> {
        let js = self.case.js;
        let evidence = self.required(js.get(&self.context, "batching")?)?;
        let snapshot = js.get(&evidence, "snapshot")?;
        let concurrency = self.number(&evidence, "concurrency")?;
        let limits = js.get(&evidence, "limits")?;
        let inputs = js.get(&evidence, "inputs")?;
        let corpus_bytes = self.number(&evidence, "corpusBytes")?;
        let peak = self.number(&snapshot, "peakInFlight")?;
        self.case.protect(embedding_evidence::peak(peak, concurrency))?;
        self.case.protect(embedding_evidence::window(
            concurrency,
            self.number(&limits, "maxItems")?,
            self.count(&inputs)?,
        ))?;
        self.case.protect(embedding_evidence::memory(
            self.number(&snapshot, "peakInFlightBytes")?,
            corpus_bytes,
        ))
    }
}
