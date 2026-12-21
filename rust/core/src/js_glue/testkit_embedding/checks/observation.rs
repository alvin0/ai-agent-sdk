use super::{Harness, Js, JsResult, Scope};
use crate::testkit::embedding_checks as policy;

impl<J: Js> Harness<J> {
    pub(super) async fn generation_only(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (_, candidate) = self.prepare("generation-only", "generation-only-plugin", false)?;
        self.case.protect(policy::plugin_kind(
            &self.case.string(js.get(&js.get(&candidate, "plugin")?, "kind")?)?,
            false,
        ))?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                self.ensure(
                    self.count(&js.call(runtime, "providers", &[])?)? >= 1.0,
                    "a generation-only runtime advertised no provider",
                )?;
                let result = self
                    .case
                    .options(&candidate, js.undefined())
                    .and_then(|options| js.call(runtime, "embeddingModel", &[options]));
                let code = match result {
                    Ok(_) => "NONE".to_owned(),
                    Err(error) => self.code(js.caught(error)?)?,
                };
                self.ensure(
                    code == crate::embedding::errors::ADAPTER_MISSING,
                    &format!(
                        "a route with no embedding adapter reported \"{code}\" instead of EMBEDDING_ADAPTER_MISSING"
                    ),
                )?;
                self.ensure(
                    self.count(&self.dispatches(&candidate)?)? == 0.0,
                    "a generation-only runtime dispatched an embedding batch",
                )
            })
            .await
    }

    pub(super) async fn embedding_only(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("embedding-only", "embedding-only-runtime", false)?;
        self.case.protect(policy::plugin_kind(
            &self.case.string(js.get(&js.get(&candidate, "plugin")?, "kind")?)?,
            true,
        ))?;
        let runtime = self.case.start(scope, &candidate, &self.timeouts).await?;
        let task = async {
            let result = self
                .timed(scope, self.case.embed(&runtime, &candidate, inputs.clone())?)
                .await?;
            self.ensure(
                self.count(&js.get(&result, "embeddings")?)? == self.count(&inputs)?,
                "a runtime carrying only an embedding plugin did not produce a vector per input",
            )?;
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
                self.ensure(
                    matches!(status.as_str(), "missing" | "partial"),
                    &format!("usage the provider did not report was published as \"{status}\""),
                )?;
                if status == "missing" {
                    self.ensure(
                        js.is_undefined(&js.get(&usage, "tokens")?),
                        "a call with no readable usage still published token counts",
                    )?;
                }
                self.ensure(
                    js.numeric(&js.opt_get(&js.get(&usage, "tokens")?, "inputTokens")?) != Some(0.0),
                    "an unreported input count was published as zero",
                )?;
                let batches = self.number(&usage, "batches")?;
                self.ensure(batches >= 1.0, "usage recorded no batch for work that was dispatched")?;
                self.ensure(
                    self.number(&usage, "providerAttempts")? >= 1.0,
                    "usage recorded no provider attempt for work that was dispatched",
                )?;
                let covered = self.number(&usage, "batchesWithUsage")?;
                self.ensure(
                    covered <= batches,
                    &format!("{covered} batches reported usage but only {batches} were dispatched"),
                )?;
                self.accounted(&usage, self.count(&inputs)?)?;
                let (unusable, _owner) = js.scoped_function(move |[warning, _, _]| {
                    let code = js.get(&warning, "code")?;
                    Ok(js.boolean(matches!(
                        js.text(&code).as_deref(),
                        Some("usage-unreported" | "usage-malformed")
                    )))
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
                self.ensure(
                    self.count(&embeddings)? == self.count(&inputs)?,
                    "the success scenario did not produce a vector per input",
                )?;
                let diagnostics = js.call(runtime, "diagnostics", &[])?;
                let encoded = self.case.string(js.stringify(diagnostics.clone())?)?;
                let content = self.case.string(js.get(&self.case.config, "contentSentinel")?)?;
                let failure = self.case.string(js.get(&self.case.hooks, "failureSentinel")?)?;
                self.ensure(
                    !encoded.contains(&content),
                    "raw document content crossed the observation privacy boundary",
                )?;
                self.ensure(
                    !encoded.contains(&failure),
                    "a private provider value crossed the observation privacy boundary",
                )?;
                let head = js.get(&embeddings, "0")?;
                if !js.nullish(&head) {
                    // The result contains numbers. Join applies JS number formatting to the
                    // complete vector without transferring each coordinate separately.
                    let rendered = self.case.string(js.call(&head, "join", &[js.string("\n")])?)?;
                    self.ensure(
                        !rendered
                            .lines()
                            .any(|value| value.len() >= 8 && encoded.contains(value)),
                        "a raw vector value crossed the observation privacy boundary",
                    )?;
                }
                self.trace_events(&diagnostics)
            })
            .await
    }

    fn trace_events(&self, diagnostics: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let (name, _owner) = js.scoped_function(move |[event, _, _]| js.get(&event, "name"))?;
        let names = js.call(&js.get(diagnostics, "events")?, "map", &[name])?;
        let set = js.new_instance("Set", &[names])?;
        for (name, message) in [
            ("sdk.embedding.call", "no logical embedding call was recorded"),
            ("sdk.embedding.batch", "no physical batch was recorded"),
            ("sdk.provider.attempt", "no provider attempt was recorded"),
        ] {
            self.ensure(js.truthy(&js.call(&set, "has", &[js.string(name)])?), message)?;
        }
        Ok(())
    }
}
