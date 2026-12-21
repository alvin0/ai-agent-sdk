use super::{Harness, Js, JsResult, Scope};
use crate::testkit::embedding_checks as policy;

impl<J: Js> Harness<J> {
    pub(super) async fn abort(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("abort", "embedding-abort-in-flight", true)?;
        let count = js.get(&inputs, "length")?;
        let limits = self.case.limits(&candidate, count.clone())?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let controller = js.new_instance("AbortController", &[])?;
                let call = self.embed(
                    (runtime, &candidate),
                    js.undefined(),
                    ("values", inputs, "purpose", Some(js.get(&controller, "signal")?)),
                )?;
                self.timed(scope, self.case.dispatch_barrier(&candidate)?).await?;
                js.call(&controller, "abort", &[])?;
                let failure = self.outcome(scope, call, Some("an aborted embedding call")).await?;
                self.case.protect(policy::abort_code(&self.code(failure)?, false))?;
                let dispatches = self.dispatches(&candidate)?;
                let (indexes, _owner) = js.scoped_function(move |[row, _, _]| {
                    js.call(&js.global_value("Array")?, "from", &[js.get(&row, "itemIndexes")?])
                })?;
                let items = js.call(&dispatches, "flatMap", &[indexes])?;
                let sent = js.new_instance("Set", &[items])?;
                self.case.protect(policy::abort_dispatch(
                    self.number(&sent, "size")?,
                    js.numeric(&count).unwrap_or(f64::NAN),
                    self.count(&dispatches)?,
                    self.number(&limits, "maxItems")?,
                ))
            })
            .await
    }

    pub(super) async fn close(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.case.js;
        let (inputs, candidate) = self.prepare("close", "embedding-abort-in-flight", true)?;
        let runtime = self.case.start(scope, &candidate, &self.timeouts).await?;
        let task: JsResult<J> = async {
            let call = self.case.embed(&runtime, &candidate, inputs)?;
            let observed = js.call(
                &call,
                "then",
                &[
                    js.function(move |_| Ok(js.undefined()))?,
                    js.function(|[error, _, _]| Ok(error))?,
                ],
            )?;
            self.timed(scope, self.case.dispatch_barrier(&candidate)?).await?;
            Ok(observed)
        }
        .await;
        let (report, again) = self.close_runtime(scope, &runtime).await?;
        self.ensure(js.equal(&report, &again), "a second close produced a different report")?;
        let observed = task?;
        self.validate_close(&self.required(report)?)?;
        let failure = self.timed(scope, self.required(observed)?).await?;
        self.ensure(
            !js.is_undefined(&failure),
            "an embedding call resolved after the runtime closed",
        )?;
        self.case.protect(policy::abort_code(&self.code(failure)?, true))?;
        self.ensure(
            self.case.count(&self.case.snapshot(&candidate)?, "cleanupCalls", 1.0)?,
            "embedding provider cleanup count is not one",
        )
    }

    fn validate_close(&self, closed: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        self.ensure(
            js.equal(&js.get(closed, "state")?, &js.string("closed")),
            "the runtime did not reach the closed state",
        )?;
        let operations = js.get(closed, "operations")?;
        let (kind, _owner) = js.scoped_function(move |[row, _, _]| {
            Ok(js.boolean(js.equal(&js.get(&row, "kind")?, &js.string("embedding-call"))))
        })?;
        let summary = js.call(&operations, "find", &[kind])?;
        self.ensure(
            !js.is_undefined(&summary),
            "the close report carries no summary for the embedding operation kind",
        )?;
        self.ensure(
            self.number(&summary, "activeAtClose")? >= 1.0,
            "the in-flight embedding call was not counted at close",
        )?;
        for row in js.elements(&operations)? {
            self.ensure(
                self.number(&row, "settled")? + self.number(&row, "unsettled")?
                    == self.number(&row, "activeAtClose")?,
                &format!(
                    "the close summary for \"{}\" does not balance against activeAtClose",
                    self.case.string(js.get(&row, "kind")?)?
                ),
            )?;
        }
        self.ensure(
            self.number(&summary, "aborted")? == self.number(&summary, "activeAtClose")?,
            "a live embedding call survived close without being aborted",
        )
    }

    pub(super) async fn retry(&self, scope: &Scope<J>, timeout: bool) -> JsResult<J, ()> {
        let label = if timeout { "timeout" } else { "retry" };
        let (inputs, candidate) = self.prepare(label, "embedding-retry-cost", false)?;
        self.case
            .run(scope, (&candidate, &self.timeouts), async |runtime| {
                let call = self.case.embed(runtime, &candidate, inputs)?;
                self.outcome(scope, call, None).await?;
                if timeout {
                    self.timeout_states(runtime)
                } else {
                    self.retry_dispatches(&candidate)
                }
            })
            .await
    }

    fn retry_dispatches(&self, candidate: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let dispatches = self.dispatches(candidate)?;
        self.ensure(
            self.count(&dispatches)? >= 2.0,
            "the retry scenario spent a single attempt, so no retry was exercised",
        )?;
        let mut rows = Vec::new();
        for row in js.elements(&dispatches)? {
            let indexes = js.call(&js.global_value("Array")?, "from", &[js.get(&row, "itemIndexes")?])?;
            let joined = js.call(&indexes, "join", &[js.string(",")])?;
            rows.push((self.case.string(joined)?, !js.truthy(&js.get(&row, "failed")?)));
        }
        self.case.protect(policy::retry_groups(&rows))?;
        let expected = js.get(candidate, "expectedAttempts")?;
        if !js.is_undefined(&expected) {
            self.case.protect(policy::retry_count(
                self.count(&dispatches)?,
                js.numeric(&expected).unwrap_or(f64::NAN),
            ))?;
        }
        Ok(())
    }

    fn timeout_states(&self, runtime: &J::Value) -> JsResult<J, ()> {
        let js = self.case.js;
        let diagnostics = js.call(runtime, "diagnostics", &[])?;
        let (is_end, _owner) = js.scoped_function(move |[event, _, _]| {
            Ok(js.boolean(
                js.equal(&js.get(&event, "name")?, &js.string("sdk.provider.attempt"))
                    && js.equal(&js.get(&event, "phase")?, &js.string("end")),
            ))
        })?;
        let ends = js.call(&js.get(&diagnostics, "events")?, "filter", &[is_end])?;
        let states = js
            .elements(&ends)?
            .iter()
            .map(|event| self.case.string(js.get(&js.get(event, "data")?, "dispatchState")?))
            .collect::<JsResult<J, Vec<_>>>()?;
        self.case.protect(policy::dispatch_states(&states))
    }
}
