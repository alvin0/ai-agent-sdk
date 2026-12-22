use super::{Cell, Js, JsResult, Rc, Run, Scope};

#[derive(Clone)]
pub(super) struct Stream<J: Js> {
    pub(super) run: Run<J>,
    route: J::Value,
    request: J::Value,
    handle: J::Value,
    iterator: J::Value,
    cursor: J::Value,
    finished: Rc<Cell<bool>>,
}

impl<J: Js> Run<J> {
    fn model_context(&self) -> JsResult<J> {
        let j = self.h.j;
        let context = if j.nullish(&self.effects) {
            j.undefined()
        } else {
            j.call_static(&self.effects, "context", &[])?
        };
        let context = if j.nullish(&context) {
            j.get_static(&self.delivery, "context")?
        } else {
            context
        };
        Ok(context)
    }
    pub(super) async fn prepare(&self, s: &Scope<J>, [route, request, tools]: [J::Value; 3]) -> JsResult<J> {
        let h = &self.h;
        let j = h.j;
        let context = self.model_context()?;
        let method = j.get_static(&self.registry, "prepareCall")?;
        let [provider, model, effort] = j.read_slots(&route, ["provider", "model", "reasoningEffort"])?;
        let mut fields = vec![("provider", provider), ("model", model)];
        if !j.is_undefined(&effort) {
            fields.push(("reasoningEffort", h.call("ReasoningEffortId", &[effort])?));
        }
        fields.push(("maxTokens", j.get_static(&request, "maxTokens")?));
        let call = j.record_static(&fields)?;
        let prepared = s
            .wait_result(Ok(j.invoke(
                &method,
                &self.registry,
                &[call, self.signal.clone(), context.clone()],
            )?))
            .await?;
        let options = h.call("copy", &[j.get_static(&request, "request")?])?;
        if j.truthy(&j.get_static(&request, "includeTools")?) {
            j.define(&options, "tools", &tools)?;
        }
        j.define(&options, "toolChoice", &j.get_static(&request, "toolChoice")?)?;
        let envelope = |messages| {
            h.call(
                "envelope",
                &[j.get_static(&prepared, "config")?, messages, options.clone()],
            )
        };
        let start = self.commit(&[("prepared", j.record_static(&[("envelope", envelope(j.array(&[])?)?)])?)])?;
        if self.is(&start, "op", "finish")? {
            let err = j.get_static(&start, "value")?;
            return h.error("ModelError", &j.read_slots(&err, ["message", "code"])?);
        }
        let messages = h.call("deepFreeze", &[j.get_static(&request, "messages")?])?;
        let summary = envelope(messages.clone())?;
        j.define(&summary, "signal", &self.signal)?;
        h.call("retainSummaryReplay", &[summary.clone(), messages])?;
        let handle = j.call_static(&prepared, "stream", &[summary.clone(), context])?;
        let iterator = h.call("iterator", std::slice::from_ref(&handle))?;
        let cursor = h.call("runModelCursor", std::slice::from_ref(&iterator))?;
        let stream = Stream {
            run: self.clone(),
            route,
            request: summary,
            handle,
            iterator,
            cursor,
            finished: Rc::default(),
        };
        let result = self.complete(s, start, stream.clone()).await;
        if !stream.finished.get() {
            stream.cleanup(s).await?;
        }
        result
    }
    async fn checkpoint(&self, s: &Scope<J>, result: J::Value) -> JsResult<J> {
        let j = self.h.j;
        let checkpoint = j.get_static(&result, "checkpoint")?;
        if !j.is_undefined(&j.get_static(&result, "hook")?) {
            let reply = self.hook(s, result, j.get_static(&checkpoint, "summary")?).await?;
            let value = j.get_static(&reply, "value")?;
            if !j.equal(&value, &j.null()) {
                return self.h.error("LifecycleHookStop", &[j.get_static(&value, "stop")?]);
            }
        }
        self.h.call("deepFreeze", &[checkpoint])
    }
    async fn complete(&self, s: &Scope<J>, start: J::Value, stream: Stream<J>) -> JsResult<J> {
        let j = self.h.j;
        let result = self.receive(s, start, Some(stream)).await?;
        let next = j.text(&j.get_static(&result, "next")?);
        if next.as_deref() == Some("overflow") {
            return Ok(j.null());
        }
        self.selected.set(next.as_deref() == Some("close"));
        match next.as_deref() {
            Some("complete") => self.checkpoint(s, result).await,
            Some("reject" | "close") => Err(j.throw(self.h.call("failure", &[j.get_static(&result, "failure")?])?)),
            _ => Ok(j.null()),
        }
    }
}

impl<J: Js> Stream<J> {
    fn record(&self, report: J::Value) -> JsResult<J, ()> {
        let r = &self.run;
        let j = r.h.j;
        r.report.replace(report.clone());
        if !j.is_undefined(&report) {
            j.opt_call_labeled(&r.delivery, ("summaryReport", "delivery.summaryReport"), &[report])?;
        }
        Ok(())
    }
    async fn collect(&self, s: &Scope<J>) -> JsResult<J, ()> {
        let value = self.run.h.j.get_static(&self.handle, "report")?;
        self.record(s.wait_result(Ok(value)).await?)
    }
    pub(super) async fn pull(&self, s: &Scope<J>) -> JsResult<J> {
        let r = &self.run;
        let h = &r.h;
        let j = h.j;
        let batch = s
            .wait_result(Ok(h.call("pull", &[r.signal.clone(), self.cursor.clone()])?))
            .await?;
        j.call_static(&r.signal, "throwIfAborted", &[])?;
        if !j.truthy(&batch) {
            return h.error(
                "Error",
                &[j.get_static(&h.call("sessionDiagnostics", &[])?, "modelReceipt")?],
            );
        }
        if j.truthy(&j.get_static(&self.route, "collect")?) && j.truthy(&j.get_static(&batch, "eof")?) {
            self.collect(s).await?;
        }
        let error = j.get_static(&batch, "error")?;
        if !j.is_undefined(&error) {
            return Err(j.throw(j.get_static(&error, "reason")?));
        }
        let eof = j.get_static(&batch, "eof")?;
        self.finished.set(j.truthy(&eof));
        let reply = j.record_static(&[
            ("kind", j.string("model")),
            ("id", j.number(0.)),
            ("chunks", j.get_static(&batch, "chunks")?),
            ("eof", eof),
        ])?;
        let sequence = if self.finished.get() {
            r.finish()?
        } else {
            j.undefined()
        };
        let report = r.report.borrow().clone();
        r.commit(&[
            ("batch", j.array(&[reply])?),
            ("modelReport", report),
            ("providerSequence", sequence),
        ])
    }
    pub(super) async fn estimate(&self, s: &Scope<J>, packet: J::Value, dispatch: J::Value) -> JsResult<J> {
        let h = &self.run.h;
        let j = h.j;
        let estimator = j.opt_get_static(&j.get_static(&h.options()?, "usagePolicy")?, "estimator")?;
        if j.is_undefined(&estimator) {
            return h.error("Error", &[j.get_static(&dispatch, "estimator")?]);
        }
        let pending = h.call(
            "estimateUsage",
            &[estimator, packet, self.request.clone(), self.run.signal.clone()],
        )?;
        self.run
            .commit(&[("estimatedUsage", s.wait_result(Ok(pending)).await?)])
    }
    async fn cleanup(&self, s: &Scope<J>) -> JsResult<J, ()> {
        let r = &self.run;
        let h = &r.h;
        let j = h.j;
        let abort = j.get_static(&r.lifetime, "abort")?;
        let class = j.get_static(&j.global()?, "Error")?;
        let message = j.get_static(&h.call("sessionDiagnostics", &[])?, "stopped")?;
        j.invoke(&abort, &r.lifetime, &[j.construct(&class, &[message])?])?;
        let close = j.get_static(&self.cursor, "close")?;
        j.invoke(&close, &self.cursor, &[j.get_static(&r.signal, "reason")?])?;
        let cleanup = j.opt_call_labeled(&self.iterator, ("return", "iterator.return"), &[])?;
        let settled = j.is_undefined(&cleanup)
            || j.truthy(
                &s.wait_result(Ok(h.call("waitForSettlement", &[cleanup, r.teardown.clone()])?))
                    .await?,
            );
        if j.truthy(&j.get_static(&self.route, "collectCleanup")?) {
            if settled {
                self.collect(s).await?;
            } else {
                self.record(h.call("snapshotUnsettledModelCall", std::slice::from_ref(&self.iterator))?)?;
            }
        }
        if !settled {
            h.error(
                "ModelError",
                &j.read_slots(&j.get_static(&self.route, "teardown")?, ["0", "1"])?,
            )?;
        }
        Ok(())
    }
}
