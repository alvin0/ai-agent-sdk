use super::{Js, JsResult, Scope, Suite, from_ref, promise};

impl<J: Js> Suite<J> {
    pub(super) async fn execute(&self, scope: &Scope<J>, scenario: &str) -> JsResult<J> {
        let js = self.js;
        let (id, route) = crate::testkit::runner::labels(scenario);
        let candidate = self.create(scenario, &id, &route)?;
        let runtime = scope.wait_result(self.open(&[js.get(&candidate, "plugin")?])).await?;
        let output = self.stream(scope, (&runtime, &candidate), scenario).await;
        let (first, second) = self.close_twice(scope, &runtime).await?;
        let output = output?;
        js.set(&output, "candidate", &candidate)?;
        js.set(&output, "sameCloseReport", &js.boolean(js.equal(&first, &second)))?;
        js.set(&output, "afterClose", &self.snapshot(&candidate)?)?;
        self.freeze(output)
    }

    pub(super) async fn close_twice(&self, scope: &Scope<J>, runtime: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let first = scope.wait_result(js.call(runtime, "close", &[])).await?;
        let second = scope.wait_result(js.call(runtime, "close", &[])).await?;
        Ok((first, second))
    }

    async fn stream(
        &self,
        scope: &Scope<J>,
        (runtime, candidate): (&J::Value, &J::Value),
        scenario: &str,
    ) -> JsResult<J> {
        let js = self.js;
        self.assert(
            js.numeric(&js.get(&self.snapshot(candidate)?, "setupCalls")?) == Some(1.0),
            "provider setup count is not one",
        )?;
        let controller = js.new_instance("AbortController", &[])?;
        let timeout = js.call(
            &js.global_value("AbortSignal")?,
            "timeout",
            &[js.get(&self.timeouts, "caseTimeoutMs")?],
        )?;
        let signal = js.combine_abort_signals(&[js.get(&controller, "signal")?, timeout])?;
        let agent = self.agent(candidate, runtime)?;
        let handle = js.call(
            &agent,
            "stream",
            &[self.config("prompt")?, js.record(&[("signal", signal)])?],
        )?;
        let events = js.array(&[])?;
        let draining = drain(js, handle.clone(), events.clone())?;
        if scenario == "abort-in-flight" {
            let entered = js.opt_call(&js.get(candidate, "control")?, "waitForDispatch", &[])?;
            self.assert(!js.is_undefined(&entered), "abort fixture has no dispatch barrier")?;
            scope.wait_result(self.within(entered)).await?;
            js.call(&handle, "abort", &[])?;
        }
        let promises = js.array(&[draining, js.get(&handle, "result")?])?;
        let result = scope
            .wait_result(js.call(&js.global_value("Promise")?, "allSettled", &[promises]))
            .await?;
        let pending = js.get(&handle, "report")?;
        let report = scope.wait_result(self.within(pending)).await?;
        let fulfilled = js.equal(&js.get(&js.get(&result, "1")?, "status")?, &js.string("fulfilled"));
        js.record(&[
            ("events", self.freeze(events)?),
            ("report", report),
            (
                "resultStatus",
                js.string(if fulfilled { "resolved" } else { "rejected" }),
            ),
            ("diagnostics", js.call(runtime, "diagnostics", &[])?),
        ])
    }
}

fn drain<J: Js>(js: J, handle: J::Value, events: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let symbol = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call(&js.global_value("Reflect")?, "get", &[handle.clone(), symbol])?;
        let iterator = js.invoke(&method, &handle, &[])?;
        let next = js.get(&iterator, "next")?;
        loop {
            let row = scope.wait_result(js.invoke(&next, &iterator, &[])).await?;
            if js.truthy(&js.get(&row, "done")?) {
                return Ok(js.undefined());
            }
            let event = js.get(&row, "value")?;
            if let Err(error) = js.call(&events, "push", from_ref(&event)) {
                let _ = scope.wait_result(js.opt_call(&iterator, "return", &[])).await;
                return Err(error);
            }
        }
    })
}
