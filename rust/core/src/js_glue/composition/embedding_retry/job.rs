use super::{Retry, aborted, wire_number};
use crate::js_glue::{
    Js, JsResult,
    promise::promise,
    session::freeze,
    sync_policy::{clone_iterable, overlay},
};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    slice::from_ref,
};

#[derive(Clone)]
pub(in crate::js_glue) struct Job<J: Js> {
    pub(super) js: J,
    pub(super) retry: Retry<J>,
    pub(super) id: J::Value,
    pub(super) request: J::Value,
    pub(super) batch: J::Value,
    pub(super) context: J::Value,
    pub(super) signal: J::Value,
    pub(super) indexes: J::Value,
    pub(super) first_failure: Option<J::Value>,
    pub(super) track: Rc<OnceCell<J::Value>>,
    pub(super) dispatch: Rc<RefCell<Option<J::Value>>>,
    pub(super) reply: Rc<RefCell<Option<J::Value>>>,
}

impl<J: Js> Job<J> {
    fn dispatch_state(&self, fallback: &str) -> J::Value {
        let js = self.js;
        self.dispatch
            .borrow()
            .clone()
            .filter(|value| !js.nullish(value))
            .unwrap_or_else(|| js.string(fallback))
    }

    pub(super) fn task(&self, succeeded: bool) -> JsResult<J, crate::io::bridge::BridgeTask> {
        let js = self.js;
        let retry = &self.retry;
        let options = retry.options.clone();
        let request = self.request.clone();
        let custom = !js.is_undefined(&js.get_static(&options, "sleep")?);
        let separate = !js.is_undefined(&js.get_static(&request, "signal")?)
            && !js.equal(&js.get_static(&request, "signal")?, &self.signal);
        let input = js.record_static(&[
            ("operation", js.string("retry")),
            ("policy", retry.policy.clone()),
            ("batchIndex", wire_number(js, self.batch.clone())?),
            ("customSleep", js.boolean(custom)),
            ("separateRequestSignal", js.boolean(separate)),
            ("succeeded", js.boolean(succeeded)),
            ("shapedErrors", js.boolean(true)),
            ("resumeFailure", js.boolean(self.first_failure.is_some())),
        ])?;
        // Retry requests jitter and delays as ordinary asynchronous effects.
        // Retain the task here so a poll never needs to marshal its operation list.
        let sync = crate::io::bridge::SyncEffects::from_dispatch(
            |_, _| Err("Unexpected synchronous retry effect".into()),
            |_| Err("Unexpected synchronous retry entropy".into()),
        );
        let packet = js.text(&js.stringify(input)?).unwrap_or_default();
        crate::embedding::task::task(&packet, sync).map_err(|err| js.error("Error", &err.to_string()))
    }

    pub(in crate::js_glue) fn effect(&self, kind: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let retry = &self.retry;
        let options = retry.options.clone();
        let request = self.request.clone();
        match kind {
            "requestAborted" => aborted(js, &js.get_static(&request, "signal")?).map(|value| js.boolean(value)),
            "attempt" => self.attempt(input, request),
            "resumeFailure" => Err(js.throw(self.first_failure.clone().unwrap_or_else(|| js.undefined()))),
            "random" => {
                let random = js.get_static(&options, "random")?;
                let random = if js.nullish(&random) {
                    js.get(&js.global_value("Math")?, "random")?
                } else {
                    random
                };
                wire_number(
                    js,
                    js.global_call("Number", &[js.invoke(&random, &js.undefined(), &[])?])?,
                )
            }
            "retry" => {
                let delay = js.global_call("Number", &[js.get_static(&input, "delayMs")?])?;
                let attempt = js.numeric(&js.get_static(&input, "attempt")?).unwrap_or_default();
                let notice = js.record_static(&[
                    ("nextAttemptNumber", js.number(attempt + 1.0)),
                    ("delayMs", delay.clone()),
                    ("failureCode", js.get_static(&input, "failureCode")?),
                ])?;
                js.opt_call(&self.context, "recordProviderRetry", &[notice])?;
                if let Err(error) = self.notify_retry(&options, input, delay) {
                    js.caught(error)?;
                }
                Ok(js.undefined())
            }
            _ => {
                let method = js.get_static(&options, "sleep")?;
                if js.nullish(&method) {
                    return Ok(js.undefined());
                }
                let delay = js.global_call("Number", &[input])?;
                js.invoke(&method, &options, &[delay, self.signal.clone()])
            }
        }
    }

    fn notify_retry(&self, options: &J::Value, input: J::Value, delay: J::Value) -> JsResult<J> {
        let js = self.js;
        let method = js.get_static(options, "onRetry")?;
        if js.nullish(&method) {
            return Ok(js.undefined());
        }
        let notice = overlay(js, input)?;
        js.set_static(&notice, "delayMs", &delay)?;
        js.set_static(&notice, "batchIndex", &self.batch)?;
        js.spread(&notice, self.route()?)?;
        let policy = self.retry.policy.clone();
        let max = if js.equal(&js.get_static(&policy, "mode")?, &js.string("normal")) {
            js.get_static(&policy, "maxRetries")?
        } else {
            js.undefined()
        };
        js.set_static(&notice, "maxRetries", &max)?;
        js.invoke(&method, options, &[notice])
    }

    fn attempt(&self, ordinal: J::Value, request: J::Value) -> JsResult<J> {
        let js = self.js;
        if aborted(js, &self.signal)? || aborted(js, &js.get_static(&request, "signal")?)? {
            return Ok(js.null());
        }
        self.dispatch.take();
        let retry = &self.retry;
        let id = self.id.clone();
        if !js.is_undefined(&id) {
            let state = freeze(
                js,
                js.record_static(&[("phase", js.string("in-flight")), ("attempt", ordinal)])?,
            )?;
            retry.save("batchStarted", &id, &state)?;
        }
        let context = self.observe()?;
        let result = js.call(&retry.dispatcher, "embedBatch", &[request, context]);
        let job = self.clone();
        promise(js, |scope| async move {
            let reply = scope.wait_result(result).await?;
            job.reply.replace(Some(reply));
            Ok(job.dispatch_state("sent"))
        })
    }

    fn observe(&self) -> JsResult<J> {
        let js = self.js;
        let start = js.opt_get_static(&self.context, "startProviderAttempt")?;
        if js.is_undefined(&self.context) || js.is_undefined(&start) {
            return Ok(self.context.clone());
        }
        // A dispatcher may retain a context indefinitely. Its handle must
        // continue forwarding after settlement without rooting the job.
        let track = self.tracker()?;
        self.retry
            .hook("observeEmbeddingContext", &[self.context.clone(), start, track])
    }

    fn tracker(&self) -> JsResult<J> {
        if let Some(track) = self.track.get() {
            return Ok(track.clone());
        }
        let js = self.js;
        let dispatch = Rc::downgrade(&self.dispatch);
        let track = js.function(move |[value, _, _]| {
            if let Some(current) = dispatch.upgrade() {
                current.replace(Some(value));
            }
            Ok(js.undefined())
        })?;
        let _ = self.track.set(track.clone());
        Ok(track)
    }

    pub(in crate::js_glue) fn describe(&self, callback: J::Value, error: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.equal(&callback, &js.string("attempt")) && !js.equal(&callback, &js.string("resumeFailure")) {
            return Ok(js.undefined());
        }
        let retry = &self.retry;
        let facts = retry.hook("normalizeModelFailure", from_ref(&error))?;
        let retry_after = js.get_static(&facts, "providerRetryAfterMs")?;
        let dispatch = self.dispatch_state("unknown");
        js.record_static(&[
            ("message", js.get_static(&facts, "message")?),
            ("failureCode", js.get_static(&facts, "code")?),
            ("status", js.get_static(&facts, "status")?),
            ("requestId", js.get_static(&facts, "requestId")?),
            (
                "original",
                js.boolean(js.is_instance(&error, &retry.constant("EmbeddingError")?)?),
            ),
            (
                "retryAfter",
                if js.is_undefined(&retry_after) {
                    js.null()
                } else {
                    wire_number(js, retry_after)?
                },
            ),
            ("dispatch", dispatch),
        ])
    }

    pub(in crate::js_glue) fn route(&self) -> JsResult<J> {
        let js = self.js;
        let request = self.request.clone();
        js.record_static(&[
            ("provider", js.get_static(&request, "provider")?),
            ("model", js.get_static(&request, "model")?),
        ])
    }

    pub(in crate::js_glue) fn error(&self, facts: &J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        js.construct(
            &self.retry.constant("EmbeddingError")?,
            &[js.get_static(facts, "message")?, js.get_static(facts, "code")?, options],
        )
    }

    pub(super) fn complete(&self, outcome: J::Value) -> JsResult<J> {
        let js = self.js;
        let freeze_method = js.get(&js.global_value("Object")?, "freeze")?;
        let records = freeze(
            js,
            js.call(&js.get_static(&outcome, "records")?, "map", &[freeze_method])?,
        )?;
        let base = js.record_static(&[
            ("batchIndex", self.batch.clone()),
            ("itemIndexes", self.indexes.clone()),
            ("attempts", js.get_static(&records, "length")?),
            ("attemptRecords", records),
        ])?;
        let state = if js.equal(&js.get_static(&outcome, "phase")?, &js.string("failed")) {
            self.failed(&outcome, &base)?
        } else {
            self.succeeded(&base)?
        };
        js.set_static(&base, "state", &state)?;
        freeze(js, base)
    }

    fn failed(&self, outcome: &J::Value, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        let facts = js.get_static(outcome, "error")?;
        let error = if js.truthy(&js.get_static(&facts, "original")?) {
            js.get_static(&facts, "cause")?
        } else {
            let options = overlay(js, facts.clone())?;
            js.spread(&options, self.route()?)?;
            let request = self.request.clone();
            let indexes = self.retry.hook("captureRequestIndexes", from_ref(&request))?;
            js.set_static(&options, "itemIndexes", &indexes)?;
            self.error(&facts, options)?
        };
        let state = freeze(
            js,
            js.record_static(&[
                ("phase", js.string("failed")),
                ("error", error),
                ("dispatch", js.get_static(outcome, "dispatch")?),
                ("retryable", js.get_static(outcome, "retryable")?),
            ])?,
        )?;
        self.retry.save("batchFailed", &self.id, &state)?;
        js.set_static(base, "warnings", &freeze(js, js.array(&[])?)?)?;
        Ok(state)
    }

    fn succeeded(&self, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reply = self
            .reply
            .take()
            .ok_or_else(|| js.error("TypeError", "Missing embedding reply"))?;
        let state = freeze(
            js,
            js.record_static(&[
                ("phase", js.string("succeeded")),
                ("vectors", js.get_static(&reply, "vectors")?),
            ])?,
        )?;
        self.retry.save("batchComplete", &self.id, &state)?;
        js.copy_defined(base, &reply, &["usage", "providerRequestId"])?;
        let warnings = js.get_static(&reply, "warnings")?;
        let warnings = if js.nullish(&warnings) {
            js.array(&[])?
        } else {
            clone_iterable(js, &warnings)?
        };
        js.set_static(base, "warnings", &freeze(js, warnings)?)?;
        Ok(state)
    }
}

mod first;
