use super::freeze;
use crate::{
    accounting::policy::{Boundary, delivery_plan},
    js_glue::{Js, JsResult},
    runtime::policy::call_first_output_ms,
};
use std::cell::Cell;

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let name = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let args_list = js.get_static(args, "1")?;
    let support = Support {
        js,
        hooks: js.get_static(args, "2")?,
    };
    let arg = |key| js.get(&args_list, key);
    match name.as_str() {
        "elapsedWithin" => {
            let number = |key| Ok(js.numeric(&arg(key)?).unwrap_or(f64::NAN));
            Ok(js.number(call_first_output_ms(number("0")?, number("1")?, number("2")?)))
        }
        "nowMonotonic" => support.now(),
        "scopeFor" => support.scope(&args_list),
        "safeFailureFromFinish" => support.failure(&arg("0")?, arg("1")?),
        "applyReceipt" => {
            support.apply(&arg("0")?, &arg("1")?, js.truthy(&arg("2")?))?;
            Ok(js.undefined())
        }
        "deliverySummary" => support.delivery(&arg("0")?, &arg("1")?, &arg("2")?),
        "validParent" => support.parent(&arg("0")?),
        "openContainedSpan" => support.span(arg("0")?, arg("1")?, arg("2")?),
        _ => Err(js.error("TypeError", "Unknown model call support method")),
    }
}

pub(super) struct Support<J: Js> {
    pub(super) js: J,
    pub(super) hooks: J::Value,
}

impl<J: Js> Support<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, key)?, &js.undefined(), args)
    }

    fn is(&self, value: &J::Value, kind: &str) -> bool {
        self.js.equal(value, &self.js.string(kind))
    }

    pub(super) fn now(&self) -> JsResult<J> {
        let js = self.js;
        let clock = js.global_value("performance")?;
        if !js.nullish(&clock) {
            let now = js.call_static(&clock, "now", &[])?;
            if !js.nullish(&now) {
                return Ok(now);
            }
        }
        js.call_static(&js.global_value("Date")?, "now", &[])
    }

    fn scope(&self, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let cache = js.get_static(args, "0")?;
        let key = js.get_static(args, "1")?;
        let id = js.get_static(args, "2")?;
        let supplied = js.get_static(args, "3")?;
        if !js.is_undefined(&supplied) {
            return Ok(supplied);
        }
        if js.is_undefined(&id) {
            return self.hook("createObservationRunScope", &[]);
        }
        let mut runs = js.call_static(&cache, "get", std::slice::from_ref(&key))?;
        if !js.truthy(&runs) {
            runs = js.new_instance("Map", &[])?;
            js.call_static(&cache, "set", &[key, runs.clone()])?;
        }
        let scope = js.call_static(&runs, "get", std::slice::from_ref(&id))?;
        if js.truthy(&scope) {
            return Ok(scope);
        }
        let scope = self.hook("createObservationRunScope", &[])?;
        js.call_static(&runs, "set", &[id, scope.clone()])?;
        Ok(scope)
    }

    pub(super) fn failure(&self, chunk: &J::Value, retry: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = |reason| js.get(&js.get_static(chunk, "reason")?, reason);
        if !self.is(&kind("kind")?, "error") && !self.is(&kind("kind")?, "aborted") {
            return Ok(js.undefined());
        }
        let failure = kind("failure")?;
        let record = js.record_static(&[
            ("type", js.string("ModelError")),
            ("message", js.get_static(&failure, "message")?),
            ("code", js.get_static(&failure, "code")?),
        ])?;
        if !js.is_undefined(&retry) {
            let retried = js.invoke(&retry, &js.undefined(), &[js.get_static(&failure, "code")?])?;
            js.extend(&record, &[("retryable", retried.clone())])?;
        }
        self.copy_if_defined(&record, &failure, "status")?;
        freeze(js, record)
    }

    pub(super) fn apply(&self, tracker: &J::Value, receipt: &J::Value, critical: bool) -> JsResult<J, ()> {
        let js = self.js;
        if !critical {
            return Ok(());
        }
        let accepted = self.is(&js.get_static(receipt, "status")?, "accepted");
        account(js, tracker, accepted, &js.get_static(receipt, "boundary")?)
    }

    pub(super) fn delivery(&self, port: &J::Value, mode: &J::Value, tracker: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(port, &js.get_static(&self.hooks, "NOOP_OBSERVATION_PORT")?) {
            return self.hook("disabledDeliverySummary", &[]);
        }
        let reached = js.get_static(tracker, "reached")?;
        let plan = delivery_plan(
            Boundary::from_rank(f64::from(rank(js, &reached))),
            self.is(mode, "operational"),
            js.numeric(&js.get_static(tracker, "rejected")?).unwrap_or(f64::NAN),
            js.numeric(&js.get_static(tracker, "pending")?).unwrap_or(f64::NAN),
        );
        let required = js.string(match plan.required {
            Boundary::None => "none",
            Boundary::LocalDurable => "local-durable",
            Boundary::RemoteAcknowledged => "remote-acknowledged",
        });
        let delivery = js.record_static(&[
            ("mode", mode.clone()),
            ("requiredBoundary", required),
            ("reachedBoundary", reached),
            ("complete", js.boolean(plan.complete)),
            ("acceptedCritical", js.get_static(tracker, "accepted")?),
            ("rejectedCritical", js.get_static(tracker, "rejected")?),
            ("pendingCritical", js.get_static(tracker, "pending")?),
        ])?;
        self.copy_if_defined(&delivery, tracker, "lastFailure")?;
        self.hook("deepFreeze", &[delivery])
    }

    fn parent(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(value)
            || !js.truthy(&self.hook("isTraceId", &[js.get_static(value, "traceId")?])?)
            || !js.truthy(&self.hook("isSpanId", &[js.get_static(value, "spanId")?])?)
            || js.type_of(&js.get_static(value, "runId")?) != crate::js_glue::Type::String
            || !js.truthy(&js.get_static(&js.get_static(value, "runId")?, "length")?)
        {
            return Ok(js.undefined());
        }
        let parent = js.record_static(&[
            ("traceId", js.get_static(value, "traceId")?),
            ("spanId", js.get_static(value, "spanId")?),
        ])?;
        let parent_id = if js.equal(&js.get_static(value, "parentSpanId")?, &js.null())
            || js.truthy(&self.hook("isSpanId", &[js.get_static(value, "parentSpanId")?])?)
        {
            js.get_static(value, "parentSpanId")?
        } else {
            js.null()
        };
        js.extend(&parent, &[("parentSpanId", parent_id.clone())])?;
        js.extend(&parent, &[("runId", js.get_static(value, "runId")?)])?;
        for key in [
            "conversationId",
            "turnId",
            "modelCallId",
            "attemptId",
            "toolCallId",
            "providerRequestId",
            "sessionId",
        ] {
            self.copy_if_defined(&parent, value, key)?;
        }
        Ok(parent)
    }

    pub(super) fn span(&self, port: J::Value, input: J::Value, tracker: J::Value) -> JsResult<J> {
        let js = self.js;
        let api = super::super::observation_port::Port {
            js,
            api: self.hooks.clone(),
        };
        let attempt = (|| {
            let open = js.get_static(&port, "openSpan")?;
            if js.equal(&open, &js.get_static(&self.hooks, "createCoreSpan")?) {
                api.core_span(input.clone())
            } else {
                js.invoke(&open, &port, std::slice::from_ref(&input))
            }
        })()
        .and_then(|span| api.read_span(span))
        .and_then(|span| self.contain(&input, &tracker, span));
        match attempt {
            Ok(Some(span)) => return Ok(span),
            Ok(None) => {
                let failure = freeze(
                    js,
                    js.record_static(&[
                        ("type", js.string("ObservationSpanError")),
                        (
                            "message",
                            js.string("observation backend returned an invalid or mismatched span identity"),
                        ),
                        ("code", js.string("OTEL_PROVIDER_UNCONFIGURED")),
                    ])?,
                )?;
                js.set_static(&tracker, "lastFailure", &failure)?;
            }
            Err(error) => {
                js.set_static(
                    &tracker,
                    "lastFailure",
                    &self.hook("safeErrorRecord", &[js.caught(error)?])?,
                )?;
            }
        }
        api.core_span(input)
    }

    fn contain(
        &self,
        input: &J::Value,
        tracker: &J::Value,
        span: Option<super::super::observation_port::ValidatedSpan<J::Value>>,
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let Some(span) = span else { return Ok(None) };
        let (Some(correlation), Some(header)) = (span.packet.get("correlation"), span.packet.get("traceparent")) else {
            return Ok(None);
        };
        let field = |key: &str| match correlation.get(key) {
            Some(value) => super::super::leaf_effect::decode(js, value),
            None => Ok(js.undefined()),
        };
        let expected = js.get_static(input, "correlation")?;
        if !js.equal(&field("runId")?, &js.get_static(input, "runId")?)
            || !js.equal(&field("modelCallId")?, &js.opt_get_static(&expected, "modelCallId")?)
        {
            return Ok(None);
        }
        let tracker = tracker.clone();
        let support = Self {
            js,
            hooks: self.hooks.clone(),
        };
        let ended = Cell::new(false);
        let finish = js.function5(move |[receiver, end, a, b, c]| {
            if !ended.replace(true)
                && let Err(error) = js.invoke(&end, &receiver, &[a, b, c])
            {
                let failure = support.hook("safeErrorRecord", &[js.caught(error)?])?;
                js.set_static(&tracker, "lastFailure", &failure)?;
            }
            Ok(js.undefined())
        })?;
        let end = js.bind_private(&finish, &[js.undefined(), span.input, span.end])?;
        // The snapshot contract permits only scalar correlation fields.
        let correlation = freeze(js, super::super::leaf_effect::decode(js, correlation)?)?;
        let header = super::super::leaf_effect::decode(js, header)?;
        freeze(
            js,
            js.record_static(&[("correlation", correlation), ("traceparent", header), ("end", end)])?,
        )
        .map(Some)
    }

    fn copy_if_defined(&self, target: &J::Value, source: &J::Value, key: &str) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get(source, key)?) {
            js.define(target, key, &js.get(source, key)?)?;
        }
        Ok(())
    }
}

fn rank<J: Js>(js: J, boundary: &J::Value) -> u8 {
    if js.equal(boundary, &js.string("remote-acknowledged")) {
        2
    } else {
        u8::from(js.equal(boundary, &js.string("local-durable")))
    }
}

pub(super) fn account<J: Js>(js: J, tracker: &J::Value, accepted: bool, boundary: &J::Value) -> JsResult<J, ()> {
    let field = if accepted { "accepted" } else { "rejected" };
    let count = js.numeric(&js.get_static(tracker, field)?).unwrap_or(f64::NAN);
    js.set_static(tracker, field, &js.number(count + 1.0))?;
    if accepted && rank(js, boundary) > rank(js, &js.get_static(tracker, "reached")?) {
        js.set_static(tracker, "reached", boundary)?;
    }
    Ok(())
}
