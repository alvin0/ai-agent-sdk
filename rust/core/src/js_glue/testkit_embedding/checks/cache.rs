use super::{Harness, Js, JsResult, Scope};

impl<J: Js> Harness<J> {
    pub(super) async fn cache(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("cache", "embedding-cache-key", false)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let store = self.case.recording_store()?;
                let scoped = self.cache_scope("cacheScope", &store)?;
                let regular = js.record(&[("cache", scoped.clone())])?;
                let count = self.count(&inputs)?;
                let (first, _) = self
                    .cached_call(
                        scope,
                        (runtime, &candidate),
                        (regular.clone(), inputs.clone(), "purpose"),
                    )
                    .await?;
                let usage = js.get(&first, "usage")?;
                self.ensure(
                    self.number(&usage, "inputsFromCache")? == 0.0,
                    "the first call reported cache hits against an empty cache",
                )?;
                self.ensure(
                    self.number(&usage, "inputsFromProvider")? == count,
                    "the first call did not send every input to the provider",
                )?;
                let written = self.count(&js.call(&store, "written", &[])?)?;
                self.ensure(
                    written == count,
                    &format!("the cache stored {written} entries for {count} inputs"),
                )?;
                let (repeat, dispatched) = self
                    .cached_call(
                        scope,
                        (runtime, &candidate),
                        (regular.clone(), inputs.clone(), "purpose"),
                    )
                    .await?;
                self.ensure(
                    self.number(&js.get(&repeat, "usage")?, "inputsFromCache")? == count,
                    "an identical repeat call did not hit the cache for every input",
                )?;
                self.ensure(dispatched == 0.0, "a fully cached call still reached the provider")?;
                self.ensure(
                    self.same_embeddings(js.get(&repeat, "embeddings")?, js.get(&first, "embeddings")?)?,
                    "the cached vectors differ from the ones the call first published",
                )?;

                self.verify_cache_misses(scope, (runtime, &candidate), [store, scoped, regular, inputs])
                    .await
            })
            .await
    }

    fn cache_scope(&self, scope: &str, store: &J::Value) -> JsResult<J> {
        let js = self.case.js;
        js.record(&[("store", store.clone()), ("scope", js.get(&self.case.config, scope)?)])
    }

    async fn verify_cache_misses(
        &self,
        scope: &Scope<J>,
        pair @ (_, candidate): (&J::Value, &J::Value),
        [store, scoped, regular, inputs]: [J::Value; 4],
    ) -> JsResult<J, ()> {
        let js = self.case.js;
        let alternate = js.record(&[("cache", self.cache_scope("alternateCacheScope", &store)?)])?;
        let scope_miss = self
            .cached_call(scope, pair, (alternate, inputs.clone(), "purpose"))
            .await?;
        let purpose_miss = self
            .cached_call(scope, pair, (regular.clone(), inputs.clone(), "alternatePurpose"))
            .await?;
        let (revise, _owner) =
            js.scoped_function(move |[value, _, _]| js.call(&value, "concat", &[js.string(" revised")]))?;
        let revised = js.call(&inputs, "map", &[revise])?;
        let content_miss = self.cached_call(scope, pair, (regular, revised, "purpose")).await?;
        let mut misses = vec![
            ("the security scope", scope_miss),
            ("the purpose", purpose_miss),
            ("the input content", content_miss),
        ];
        if !js.is_undefined(&js.get(candidate, "alternateDimensions")?) {
            let options = js.record(&[
                ("cache", scoped),
                ("dimensions", js.get(candidate, "alternateDimensions")?),
            ])?;
            misses.push((
                "the dimensions",
                self.cached_call(scope, pair, (options, inputs, "purpose")).await?,
            ));
        }
        for (label, (result, dispatched)) in misses {
            self.case.protect(crate::testkit::embedding_checks::cache_miss(
                label,
                self.number(&js.get(&result, "usage")?, "inputsFromCache")?,
                dispatched,
            ))?;
        }
        Ok(())
    }

    async fn cached_call(
        &self,
        scope: &Scope<J>,
        (runtime, candidate): (&J::Value, &J::Value),
        (options, inputs, purpose): (J::Value, J::Value, &str),
    ) -> JsResult<J, (J::Value, f64)> {
        let before = self.count(&self.dispatches(candidate)?)?;
        let call = self.embed((runtime, candidate), options, ("values", inputs, purpose, None))?;
        let result = self.timed(scope, call).await?;
        Ok((result, self.count(&self.dispatches(candidate)?)? - before))
    }

    fn same_embeddings(&self, actual: J::Value, expected: J::Value) -> JsResult<J, bool> {
        let js = self.case.js;
        let same_vector = js.get(&self.case.hooks, "policy")?;
        let (matches, _owner) = js.scoped_function(move |[value, index, _]| {
            let index = js.global_call("String", &[index])?;
            let vector = js.get(&expected, &js.text(&index).unwrap_or_default())?;
            let vector = if js.nullish(&vector) { js.array(&[])? } else { vector };
            js.invoke(
                &same_vector,
                &js.undefined(),
                &[js.string("testkit.sameVector"), js.array(&[value, vector])?],
            )
        })?;
        Ok(js.truthy(&js.call(&actual, "every", &[matches])?))
    }

    pub(super) async fn space(&self, scope: &Scope<J>, fallback: bool) -> JsResult<J, ()> {
        let js = self.case.js;
        let label = if fallback { "fallback" } else { "space" };
        let (inputs, candidate) = self.prepare(label, "embedding-space-mismatch", false)?;
        let foreign = self.case.space(&candidate)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let before = if fallback {
                    None
                } else {
                    Some(self.count(&self.dispatches(&candidate)?)?)
                };
                let case = self.case.clone();
                let (runtime_handle, candidate_handle, input_handle) =
                    (runtime.clone(), candidate.clone(), inputs.clone());
                let (request, _owner) = js.scoped_function(move |_| {
                    let options = case.options(&candidate_handle, js.record(&[("expectedSpace", foreign.clone())])?)?;
                    let model = js.call(&runtime_handle, "embeddingModel", &[options])?;
                    let request = js.record(&[
                        ("value", case.probe(&input_handle)?),
                        ("purpose", js.get(&case.config, "purpose")?),
                    ])?;
                    js.call(&model, "embed", &[request])
                })?;
                let ready = js.call(&js.global_value("Promise")?, "resolve", &[])?;
                let result = js.call(&ready, "then", &[request])?;
                let failure = self
                    .outcome(
                        scope,
                        result,
                        Some("a call whose expected embedding space is incompatible"),
                    )
                    .await?;
                let code = self.code(failure)?;
                self.case
                    .protect(crate::testkit::embedding_checks::space_code(&code, fallback))?;
                if let Some(before) = before {
                    return self.ensure(
                        self.count(&self.dispatches(&candidate)?)? == before,
                        "an incompatible embedding space still reached the provider",
                    );
                }
                self.no_fallback(scope, (runtime, &candidate), &inputs).await
            })
            .await
    }

    async fn no_fallback(
        &self,
        scope: &Scope<J>,
        pair @ (_, candidate): (&J::Value, &J::Value),
        inputs: &J::Value,
    ) -> JsResult<J, ()> {
        let js = self.case.js;
        let embed = |options| self.embed(pair, options, ("value", self.case.probe(inputs)?, "purpose", None));
        let own = self.timed(scope, embed(js.undefined())?).await?;
        if !js.is_undefined(&js.get(candidate, "foreignModel")?) {
            let other = self
                .timed(
                    scope,
                    embed(js.record(&[("model", js.get(candidate, "foreignModel")?)])?)?,
                )
                .await?;
            self.ensure(
                !js.equal(&js.get(&other, "space")?, &js.get(&own, "space")?),
                "the two declared model generations resolved to one embedding space, \
                 so the scenario cannot show that no fallback exists",
            )?;
        }
        let model = js.get(candidate, "model")?;
        let foreign = js.get(candidate, "foreignModel")?;
        let (unauthorized, _owner) = js.scoped_function(move |[row, _, _]| {
            let selected = js.get(&row, "model")?;
            Ok(js
                .boolean(!js.equal(&selected, &model) && (js.is_undefined(&foreign) || !js.equal(&selected, &foreign))))
        })?;
        let dispatch = js.call(&self.dispatches(candidate)?, "find", &[unauthorized])?;
        self.ensure(
            js.is_undefined(&dispatch),
            "a request went out under a model the caller never asked for; there is no fallback across embedding spaces",
        )
    }
}
