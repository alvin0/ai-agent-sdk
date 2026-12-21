use super::{Harness, Js, JsResult, Scope};
use crate::testkit::embedding_checks as policy;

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
                self.ensure(
                    actual_count == expected_count,
                    &format!("a reordered response yielded {actual_count} vectors for {expected_count} inputs"),
                )?;
                self.ensure(
                    js.is_undefined(&js.get(&js.get(&result, "profile")?, "postProcessing")?),
                    "embedding-reordered-response must declare no post-processing, \
                 otherwise vector fidelity is unobservable",
                )?;
                let produced = self
                    .case
                    .effect(js.get(&candidate, "control")?, "providerVectors", Vec::new())?;
                self.case.protect(policy::mapped_vector_count(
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
        self.ensure(
            self.count(&succeeded)? >= 2.0,
            "the batching corpus was sent as a single batch, so no bound was exercised",
        )?;
        let mut seen = Vec::new();
        for row in js.elements(&succeeded)? {
            let indexes = js.get(&row, "itemIndexes")?;
            let size = self.count(&indexes)?;
            let max_items = self.number(&limits, "maxItems")?;
            self.ensure(size >= 1.0, "a batch was dispatched carrying no item")?;
            self.ensure(
                size <= max_items,
                &format!("a batch carried {size} items, over the declared bound of {max_items}"),
            )?;
            let indexes = js.elements(&indexes)?;
            if size > 1.0 {
                self.batch_payload(&inputs, &indexes, &limits)?;
            }
            seen.extend(indexes);
        }
        let count = self.count(&inputs)?;
        let seen_numbers = seen
            .iter()
            .map(|value| js.numeric(value).unwrap_or(f64::NAN))
            .collect::<Vec<_>>();
        self.case.protect(policy::batch_placements(&seen_numbers, count))
    }

    fn batch_payload(&self, inputs: &J::Value, indexes: &[J::Value], limits: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let (mut tokens, mut bytes) = (0.0, 0.0);
        for index in indexes {
            let key = self.case.string(index.clone())?;
            let size = js.utf8_bytes(&js.get(inputs, &key)?).unwrap_or_default();
            tokens += (size / 4.0).ceil();
            bytes += size;
        }
        let max_tokens = self.number(limits, "maxTokens")?;
        let max_bytes = self.number(limits, "maxBytes")?;
        self.ensure(
            tokens <= max_tokens,
            &format!("a multi-item batch estimated {tokens} tokens, over the declared bound of {max_tokens}"),
        )?;
        self.ensure(
            bytes <= max_bytes,
            &format!("a multi-item batch carried {bytes} content bytes, over the declared bound of {max_bytes}"),
        )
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
        self.ensure(peak >= 1.0, "fixture reported no in-flight attempt at all")?;
        self.ensure(
            peak <= concurrency,
            &format!("{peak} attempts were in flight at once, over the configured bound of {concurrency}"),
        )?;
        let window = concurrency * self.number(&limits, "maxItems")?;
        let count = self.count(&inputs)?;
        self.ensure(
            window < count,
            &format!(
                "the in-flight window of {window} items covers the whole corpus of {count}, so boundedness is untested"
            ),
        )?;
        let peak_bytes = self.number(&snapshot, "peakInFlightBytes")?;
        self.ensure(peak_bytes > 0.0, "fixture reported no in-flight payload bytes")?;
        self.ensure(
            peak_bytes < corpus_bytes,
            &format!(
                "peak in-flight payload of {peak_bytes} bytes reached the whole corpus of {corpus_bytes}; \
                      memory of one logical call must not scale with the corpus"
            ),
        )
    }
}
