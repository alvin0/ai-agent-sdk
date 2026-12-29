use super::{Harness, Js, JsResult, Scope};
use crate::testkit::embedding_checks;
use crate::testkit::embedding_evidence;

impl<J: Js> Harness<J> {
    pub(super) async fn generation_only(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (_, candidate) = self.prepare("generation-only", "generation-only-plugin", false)?;
        self.case.protect(embedding_checks::plugin_kind(
            &self.case.string(js.get(&js.get(&candidate, "plugin")?, "kind")?)?,
            false,
        ))?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                self.case.protect(embedding_evidence::providers(self.count(&js.call(
                    runtime,
                    "providers",
                    &[],
                )?)?))?;
                let result = self
                    .case
                    .options(&candidate, js.undefined())
                    .and_then(|options| js.call(runtime, "embeddingModel", &[options]));
                let code = match result {
                    Ok(_) => "NONE".to_owned(),
                    Err(error) => self.code(js.caught(error)?)?,
                };
                self.case.protect(embedding_evidence::missing_adapter(&code))?;
                self.case.protect(embedding_evidence::no_dispatch(
                    self.count(&self.dispatches(&candidate)?)?,
                ))
            })
            .await
    }

    pub(super) async fn embedding_only(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("embedding-only", "embedding-only-runtime", false)?;
        self.case.protect(embedding_checks::plugin_kind(
            &self.case.string(js.get(&js.get(&candidate, "plugin")?, "kind")?)?,
            true,
        ))?;
        let runtime = self.case.start(scope, &candidate, &self.timeouts).await?;
        let task = async {
            let result = self
                .timed(scope, self.case.embed(&runtime, &candidate, inputs.clone())?)
                .await?;
            self.case.protect(embedding_evidence::plugin_vectors(
                self.count(&js.get(&result, "embeddings")?)?,
                self.count(&inputs)?,
            ))?;
            self.ensure(
                self.valid_string(&js.get(&result, "space")?),
                "the result of an embedding-only runtime carries no Space_Id",
            )
        }
        .await;
        let (report, _) = self.close_runtime(scope, &runtime).await?;
        task?;
        self.ensure(
            js.equal(&js.get(&self.required(report)?, "state")?, &js.string("closed")),
            "a runtime carrying only an embedding plugin did not close cleanly",
        )?;
        self.ensure(
            self.case.count(&self.case.snapshot(&candidate)?, "cleanupCalls", 1.0)?,
            "embedding provider cleanup count is not one",
        )
    }

    pub(super) async fn usage(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("usage", "embedding-missing-usage", false)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let result = self
                    .timed(scope, self.case.embed(runtime, &candidate, inputs.clone())?)
                    .await?;
                let usage = js.get(&result, "usage")?;
                let status = self.case.string(js.get(&usage, "status")?)?;
                if self.case.protect(embedding_evidence::coverage(&status))? {
                    self.ensure(
                        js.is_undefined(&js.get(&usage, "tokens")?),
                        "a call with no readable usage still published token counts",
                    )?;
                }
                let input = js.numeric(&js.opt_get(&js.get(&usage, "tokens")?, "inputTokens")?);
                self.case.protect(embedding_evidence::input_tokens(input))?;
                let batches = self.number(&usage, "batches")?;
                self.case.protect(embedding_evidence::dispatched(batches))?;
                self.case.protect(embedding_evidence::provider_attempts(
                    self.number(&usage, "providerAttempts")?,
                ))?;
                let covered = self.number(&usage, "batchesWithUsage")?;
                self.case.protect(embedding_evidence::covered(covered, batches))?;
                self.accounted(&usage, self.count(&inputs)?)?;
                let (unusable, _owner) = js.scoped_function(move |[warning, _, _]| {
                    let code = js.get(&warning, "code")?;
                    Ok(js.boolean(embedding_evidence::usage_warning(js.text(&code).as_deref())))
                })?;
                let warnings = js.call(&js.get(&result, "warnings")?, "some", &[unusable])?;
                self.ensure(js.truthy(&warnings), "unusable provider usage produced no warning")
            })
            .await
    }

    pub(super) async fn privacy(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("privacy", "embedding-success", false)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let result = self
                    .timed(scope, self.case.embed(runtime, &candidate, inputs.clone())?)
                    .await?;
                let embeddings = js.get(&result, "embeddings")?;
                self.case.protect(embedding_evidence::success_vectors(
                    self.count(&embeddings)?,
                    self.count(&inputs)?,
                ))?;
                let diagnostics = js.call(runtime, "diagnostics", &[])?;
                let encoded = self.case.string(js.stringify(diagnostics.clone())?)?;
                let content = self.case.string(js.get(&self.case.config, "contentSentinel")?)?;
                let failure = self.case.string(js.get(&self.case.hooks, "failureSentinel")?)?;
                self.case
                    .protect(embedding_evidence::privacy(&encoded, &content, &failure))?;
                let head = js.get(&embeddings, "0")?;
                if !js.nullish(&head) {
                    // The result contains numbers. Join applies JS number formatting to the
                    // complete vector without transferring each coordinate separately.
                    let rendered = self.case.string(js.call(&head, "join", &[js.string("\n")])?)?;
                    self.case
                        .protect(embedding_evidence::vector_privacy(&encoded, &rendered))?;
                }
                self.trace_events(&diagnostics)
            })
            .await
    }

    fn trace_events(&self, diagnostics: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let (name, _owner) = js.scoped_function(move |[event, _, _]| js.get(&event, "name"))?;
        let names = js.call(&js.get(diagnostics, "events")?, "map", &[name])?;
        let names = js
            .elements(&names)?
            .iter()
            .filter_map(|value| js.text(value))
            .collect::<Vec<_>>();
        self.case.protect(embedding_evidence::trace(&names))
    }
}
