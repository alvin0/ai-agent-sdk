use super::{Cell, Js, JsResult, Rc, Run, Scope};
use crate::js_glue::Type;

/// Chunks read from the summary model before they are committed.
const BATCH_SIZE: f64 = 32.;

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
            fields.push(("reasoningEffort", effort));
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
        let options = h.copy(j.get_static(&request, "request")?)?;
        if j.truthy(&j.get_static(&request, "includeTools")?) {
            let copy = j.get_static(&h.api, "requestTool")?;
            let tools = j.call_static(&tools, "map", &[copy])?;
            j.extend(&options, &[("tools", tools)])?;
        }
        j.extend(&options, &[("toolChoice", j.get_static(&request, "toolChoice")?)])?;
        let envelope = |messages: J::Value| -> JsResult<J> {
            let envelope = h.copy(j.get_static(&prepared, "config")?)?;
            j.extend(&envelope, &[("messages", messages.clone())])?;
            j.spread(&envelope, options.clone())?;
            Ok(envelope)
        };
        let start = self.commit(&[("prepared", j.record_static(&[("envelope", envelope(j.array(&[])?)?)])?)])?;
        if self.is(&start, "op", "finish")? {
            let err = j.get_static(&start, "value")?;
            return h.error("ModelError", &j.read_slots(&err, ["message", "code"])?);
        }
        // The engine's packet is a tree that no one else holds.
        let messages = h.call("freezePacket", &[j.get_static(&request, "messages")?])?;
        let summary = envelope(messages.clone())?;
        j.extend(&summary, &[("signal", self.signal.clone())])?;
        h.call("retainSummaryReplay", &[summary.clone(), messages])?;
        let handle = j.call_static(&prepared, "stream", &[summary.clone(), context])?;
        let iterator = iterate(j, &handle)?;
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
            self.hear(s).await?;
            let value = j.get_static(&reply, "value")?;
            if !j.equal(&value, &j.null()) {
                return self.h.error("LifecycleHookStop", &[j.get_static(&value, "stop")?]);
            }
            // A compaction that is a run of its own does not succeed once its caller has cut off a hook.
            if !j.is_undefined(&j.get_static(&self.delivery, "runId")?) {
                j.call_static(&self.parent, "throwIfAborted", &[])?;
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
            Some("reject" | "close") => {
                let [message, code] = j.read_slots(&j.get_static(&result, "failure")?, ["message", "code"])?;
                let error = j.new_instance("Error", &[message])?;
                if !j.is_undefined(&code) {
                    j.set_static(&error, "code", &code)?;
                }
                Err(j.throw(error))
            }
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
    // Read through the first refused chunk. Reading further can commit usage before cancellation.
    fn window(&self) -> JsResult<J> {
        let j = self.run.h.j;
        let [bytes, events] = j.read_slots(&self.run.policy, ["maxSummaryResponseBytes", "maxSummaryStreamEvents"])?;
        let through = |value| j.number(j.numeric(value).unwrap_or(f64::INFINITY) + 1.);
        j.record_static(&[
            ("size", j.number(BATCH_SIZE)),
            ("readBytes", through(&bytes)),
            ("readChunks", through(&events)),
        ])
    }
    /// Read one batch. An abort settles the read without waiting for the model.
    fn batch(&self) -> JsResult<J> {
        let h = &self.run.h;
        let j = h.j;
        let cursor = self.cursor.clone();
        let read = j.function(move |[limit, _, _]| {
            let ignore = j.function(move |_| Ok(j.undefined()))?;
            j.call_static(&cursor, "pull", &[limit, j.boolean(false), ignore])
        })?;
        let first = j.function(move |[batches, _, _]| j.opt_get_static(&batches, "0"))?;
        let limits = j.array(&[self.window()?])?;
        h.call("applyEffects", &[self.run.signal.clone(), limits, read, first])
    }
    pub(super) async fn pull(&self, s: &Scope<J>) -> JsResult<J> {
        let r = &self.run;
        let h = &r.h;
        let j = h.j;
        let batch = s.wait_result(Ok(self.batch()?)).await?;
        j.call_static(&r.signal, "throwIfAborted", &[])?;
        if !j.truthy(&batch) {
            return Err(j.error("Error", "Missing compaction model receipt"));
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
        let stopped = j.new_instance("Error", &[j.string("Compaction stopped")])?;
        j.invoke(&abort, &r.lifetime, &[stopped])?;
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
            let [message, code] = j.read_slots(&j.get_static(&self.route, "teardown")?, ["0", "1"])?;
            let error = j.new_instance("Error", &[message])?;
            j.set_static(&error, "code", &code)?;
            return Err(j.throw(error));
        }
        Ok(())
    }
}

/// `handle[Symbol.asyncIterator]()`, with the engine's errors for a bad handle.
fn iterate<J: Js>(j: J, handle: &J::Value) -> JsResult<J> {
    let kind = match j.type_of(handle) {
        Type::Undefined => "undefined",
        Type::Null => "null",
        _ => {
            let source = j.global_call("Object", std::slice::from_ref(handle))?;
            let key = [source, j.iterator_key(true)?, handle.clone()];
            let open = j.call_static(&j.global_value("Reflect")?, "get", &key)?;
            return j
                .invoke(&open, handle, &[])
                .or_else(|error| j.member_failure(&open, "handle[Symbol.asyncIterator]", error));
        }
    };
    let message = format!("Cannot read properties of {kind} (reading 'Symbol(Symbol.asyncIterator)')");
    Err(j.error("TypeError", &message))
}
