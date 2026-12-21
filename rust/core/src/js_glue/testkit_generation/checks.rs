use super::{Js, JsResult, Scope, Suite, Type};

impl<J: Js> Suite<J> {
    pub(super) async fn check(&self, scope: &Scope<J>, name: &str) -> JsResult<J, ()> {
        let js = self.js;
        match name {
            "inert-construction" => self.inert(&self.create("success", "inert", "inert-route")?),
            "marker-kind-preflight" => {
                self.marker(scope, "wrong-kind", ("kind", js.string("wrong-provider-kind")))
                    .await
            }
            "marker-version-preflight" => {
                self.marker(scope, "wrong-version", ("apiVersion", js.number(2.0)))
                    .await
            }
            "duplicate-route-preflight" => {
                let first = self.create("success", "duplicate-a", "shared-route")?;
                let second = self.create("success", "duplicate-b", "shared-route")?;
                self.rejects(scope, &[js.get(&first, "plugin")?, js.get(&second, "plugin")?])
                    .await?;
                self.inert(&first)?;
                self.inert(&second)
            }
            "transactional-rollback" => self.rollback(scope).await,
            "success-stream-order" => {
                let value = self.execute(scope, "success").await?;
                self.stream_order(&value)?;
                self.success.replace(Some(value));
                Ok(())
            }
            "complete-usage" => {
                let value = self.required(&self.success)?;
                self.usage(
                    "complete",
                    &js.get(&value, "report")?,
                    js.record(&[(
                        "expected",
                        js.get(&js.get(&value, "candidate")?, "expectedTotalTokens")?,
                    )])?,
                )
            }
            "observation-correlation-privacy" => self.observation(&self.required(&self.success)?),
            "idempotent-cleanup" => {
                let value = self.required(&self.success)?;
                self.assert(
                    js.truthy(&js.get(&value, "sameCloseReport")?),
                    "close report identity changed",
                )?;
                let snapshot = js.get(&value, "afterClose")?;
                self.snapshot_counts(snapshot.clone(), (1.0, 1.0), js.get(&snapshot, "dispatchCalls")?)
            }
            _ => self.check_terminal(scope, name).await,
        }
    }

    async fn check_terminal(&self, scope: &Scope<J>, name: &str) -> JsResult<J, ()> {
        let js = self.js;
        match name {
            "retry-success-accounting" => self.retry(&self.execute(scope, "retry-success").await?, true),
            "retry-exhaustion-accounting" => self.retry(&self.execute(scope, "retry-exhaustion").await?, false),
            "missing-usage-honesty" | "malformed-usage-honesty" => {
                let (scenario, kind) = if name == "missing-usage-honesty" {
                    ("missing-usage", "missing")
                } else {
                    ("malformed-usage", "malformed")
                };
                let value = self.execute(scope, scenario).await?;
                let report = js.get(&value, "report")?;
                let facts = js.object()?;
                if kind == "malformed" {
                    js.set(&facts, "errors", &js.get(&report, "errors")?)?;
                }
                self.usage(kind, &report, facts)
            }
            "in-flight-cancellation" => {
                let value = self.execute(scope, "abort-in-flight").await?;
                self.status(&value, "aborted", "cancelled run was not aborted")?;
                self.result(&value, "rejected", "cancelled result did not reject")
            }
            "bounded-stream-failure" => {
                let value = self.execute(scope, "stream-bound-failure").await?;
                self.bounded.replace(Some(value.clone()));
                self.expected_failure(&value)
            }
            "failure-redaction" => {
                let value = self.required(&self.bounded)?;
                self.private(
                    js.array(&[
                        js.get(&value, "events")?,
                        js.get(&value, "report")?,
                        js.get(&value, "diagnostics")?,
                    ])?,
                    "failureSentinel",
                    "private provider failure crossed a support-safe boundary",
                )
            }
            "cleanup-failure-containment" => self.cleanup_failure(scope).await,
            "empty-catalog" => self.catalog(scope, false).await,
            "failed-catalog-explicit-call" => self.catalog(scope, true).await,
            _ => Err(js.error("Error", "Unknown provider conformance check")),
        }
    }

    fn inert(&self, case: &J::Value) -> JsResult<J, ()> {
        self.snapshot_counts(self.snapshot(case)?, (0.0, 0.0), self.js.number(0.0))
    }

    async fn marker(&self, scope: &Scope<J>, id: &str, (key, invalid): (&str, J::Value)) -> JsResult<J, ()> {
        let js = self.js;
        let case = self.create("success", id, &format!("{id}-route"))?;
        let plugin = js.object()?;
        js.spread(&plugin, js.get(&case, "plugin")?)?;
        js.set(&plugin, key, &invalid)?;
        self.rejects(scope, &[plugin]).await?;
        self.inert(&case)
    }

    async fn rejects(&self, scope: &Scope<J>, plugins: &[J::Value]) -> JsResult<J, ()> {
        match scope.wait_result(self.open(plugins)).await {
            Ok(runtime) => {
                scope.wait_result(self.js.call(&runtime, "close", &[])).await?;
                self.assert(false, "invalid provider construction unexpectedly succeeded")
            }
            Err(error) => {
                self.js.caught(error)?;
                Ok(())
            }
        }
    }

    async fn rollback(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let case = self.create("success", "rollback-first", "rollback-first-route")?;
        let failure = self.freeze(js.record(&[
            ("kind", js.string("model-provider-plugin")),
            ("apiVersion", js.number(1.0)),
            ("id", js.string("rollback-failure")),
            ("displayName", js.string("Rollback failure")),
            (
                "routes",
                self.freeze(js.array(&[js.string("rollback-failure-route")])?)?,
            ),
            (
                "setup",
                js.function(move |_| Err(js.error("Error", "testkit rollback trigger")))?,
            ),
        ])?)?;
        self.rejects(scope, &[js.get(&case, "plugin")?, failure]).await?;
        self.snapshot_counts(self.snapshot(&case)?, (1.0, 1.0), js.number(0.0))
    }

    async fn cleanup_failure(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let case = self.create("cleanup-failure", "cleanup-failure", "cleanup-failure-route")?;
        let runtime = scope.wait_result(self.open(&[js.get(&case, "plugin")?])).await?;
        let pending = js.call(&runtime, "close", &[])?;
        let first = scope
            .wait_result(self.invoke("within", &[pending, js.get(&self.timeouts, "closeTimeoutMs")?]))
            .await?;
        let second = scope.wait_result(js.call(&runtime, "close", &[])).await?;
        self.assert(
            js.equal(&first, &second),
            "cleanup failure changed close report identity",
        )?;
        let components = js.get(&first, "components")?;
        let (check, _owner) = js.scoped_function(move |[row, _, _]| {
            Ok(js.boolean(
                js.equal(&js.get(&row, "kind")?, &js.string("provider-registration"))
                    && js.equal(&js.get(&row, "status")?, &js.string("failed")),
            ))
        })?;
        self.assert(
            js.truthy(&js.call(&components, "some", &[check])?),
            "cleanup failure was not retained",
        )?;
        self.assert(
            js.numeric(&js.get(&self.snapshot(&case)?, "cleanupCalls")?) == Some(1.0),
            "failed cleanup was retried or skipped",
        )?;
        self.private(
            js.array(&[first, js.call(&runtime, "diagnostics", &[])?])?,
            "failureSentinel",
            "private provider failure crossed a support-safe boundary",
        )
    }

    async fn catalog(&self, scope: &Scope<J>, failed: bool) -> JsResult<J, ()> {
        let js = self.js;
        let scenario = if failed { "catalog-failure" } else { "catalog-empty" };
        let case = self.create(scenario, scenario, &format!("{scenario}-route"))?;
        self.inert(&case)?;
        let runtime = scope.wait_result(self.open(&[js.get(&case, "plugin")?])).await?;
        let result = self.catalog_check(scope, (&case, &runtime), failed).await;
        self.close_twice(scope, &runtime).await?;
        result?;
        self.assert(
            js.numeric(&js.get(&self.snapshot(&case)?, "cleanupCalls")?) == Some(1.0),
            "provider cleanup count is not one",
        )
    }

    async fn catalog_check(
        &self,
        scope: &Scope<J>,
        (case, runtime): (&J::Value, &J::Value),
        failed: bool,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let options = js.record(&[("refresh", js.string("force"))])?;
        let catalog = scope
            .wait_result(js.call(runtime, "modelCatalog", &[js.get(case, "route")?, options]))
            .await?;
        let matches = |state: &str| Ok::<_, J::Error>(js.equal(&js.get(&catalog, "state")?, &js.string(state)));
        let matches = if failed {
            matches("unavailable")?
        } else {
            matches("empty")? || matches("static")?
        };
        self.assert(
            matches && js.numeric(&js.get(&js.get(&catalog, "models")?, "length")?) == Some(0.0),
            if failed {
                "failed catalog was not unavailable"
            } else {
                "empty catalog state was not explicit"
            },
        )?;
        if failed {
            let agent = self.agent(case, runtime)?;
            let value = scope
                .wait_result(js.call(&agent, "generate", &[js.string("explicit model remains callable")]))
                .await?;
            self.status(&value, "success", "catalog failure blocked explicit invocation")?;
        }
        Ok(())
    }

    fn stream_order(&self, value: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let report = js.get(value, "report")?;
        let (project, _owner) = js.scoped_function(move |[event, _, _]| {
            js.record(&[
                ("runId", js.get(&event, "runId")?),
                ("sequence", js.get(&event, "sequence")?),
                ("type", js.get(&event, "type")?),
            ])
        })?;
        self.policy(
            "stream",
            js.record(&[
                ("status", js.get(&report, "status")?),
                ("resultStatus", js.get(value, "resultStatus")?),
                ("runId", js.get(&report, "runId")?),
                ("events", js.call(&js.get(value, "events")?, "map", &[project])?),
            ])?,
        )
    }

    fn usage(&self, kind: &str, report: &J::Value, facts: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.set(&facts, "kind", &js.string(kind))?;
        js.set(&facts, "usage", &js.get(report, "usage")?)?;
        self.policy("usage", facts)
    }

    fn status(&self, value: &J::Value, status: &str, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        self.assert(
            js.equal(&js.get(&js.get(value, "report")?, "status")?, &js.string(status)),
            message,
        )
    }

    fn result(&self, value: &J::Value, status: &str, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        self.assert(js.equal(&js.get(value, "resultStatus")?, &js.string(status)), message)
    }

    fn retry(&self, value: &J::Value, success: bool) -> JsResult<J, ()> {
        let js = self.js;
        self.status(
            value,
            if success { "success" } else { "error" },
            "retry terminal status differs",
        )?;
        let calls = js.get(&js.get(value, "report")?, "modelCalls")?;
        self.assert(
            js.numeric(&js.get(&calls, "length")?) == Some(1.0),
            "retry created more than one logical call",
        )?;
        let attempts = js.get(&js.get(&calls, "0")?, "attempts")?;
        let mut expected = js.get(&js.get(value, "candidate")?, "expectedAttempts")?;
        if js.nullish(&expected) {
            expected = js.number(2.0);
        }
        self.assert(
            js.equal(&js.get(&attempts, "length")?, &expected),
            "physical attempt count differs",
        )?;
        let (check, _owner) = js.scoped_function(move |[attempt, index, _]| {
            Ok(js.boolean(js.numeric(&js.get(&attempt, "attemptNumber")?) == js.numeric(&index).map(|n| n + 1.0)))
        })?;
        self.assert(
            js.truthy(&js.call(&attempts, "every", &[check])?),
            "attempt numbers are unstable",
        )?;
        if success {
            self.result(value, "resolved", "retry success rejected")
        } else {
            self.result(value, "rejected", "retry exhaustion resolved")
        }
    }

    fn expected_failure(&self, value: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let expected = js.get(&js.get(value, "candidate")?, "expectedFailureCode")?;
        self.assert(
            js.type_of(&expected) == Type::String && js.truthy(&expected),
            "bounded stream fixture has no expected failure code",
        )?;
        self.status(value, "error", "bounded stream run did not fail")?;
        self.result(value, "rejected", "bounded stream result resolved")?;
        let report = js.get(value, "report")?;
        let (check, _owner) =
            js.scoped_function(move |[error, _, _]| Ok(js.boolean(js.equal(&js.get(&error, "code")?, &expected))))?;
        self.assert(
            js.truthy(&js.call(&js.get(&report, "errors")?, "some", &[check])?),
            "bounded stream failure code is absent",
        )?;
        self.assert(
            js.equal(
                &js.get(&js.get(&report, "usage")?, "authoritative")?,
                &js.boolean(false),
            ),
            "bounded stream failure invented authoritative usage",
        )
    }

    fn private(&self, value: J::Value, key: &str, message: &str) -> JsResult<J, ()> {
        let js = self.js;
        self.policy(
            "private",
            js.record(&[
                ("encoded", js.stringify(value)?),
                ("needle", self.config(key)?),
                ("message", js.string(message)),
            ])?,
        )
    }

    fn observation(&self, value: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let diagnostics = js.get(value, "diagnostics")?;
        self.private(
            diagnostics.clone(),
            "prompt",
            "prompt crossed observation privacy boundary",
        )?;
        let (filter, _filter) = js.scoped_function(move |[event, _, _]| {
            Ok(js.boolean(js.equal(&js.get(&event, "name")?, &js.string("sdk.model.call"))))
        })?;
        let events = js.call(&js.get(&diagnostics, "events")?, "filter", &[filter])?;
        self.assert(
            js.numeric(&js.get(&events, "length")?) == Some(2.0),
            "model-call lifecycle is unbalanced",
        )?;
        let report = js.get(value, "report")?;
        let (check, _check) = js.scoped_function(move |[event, _, _]| {
            Ok(js.boolean(js.equal(
                &js.get(&js.get(&event, "correlation")?, "runId")?,
                &js.get(&report, "runId")?,
            )))
        })?;
        self.assert(
            js.truthy(&js.call(&events, "every", &[check])?),
            "observation run correlation changed",
        )
    }
}
