mod attempt;
mod local;
mod registers;
mod span;

use super::{
    from_host, policy, scalar,
    session_config::{hook, set_defined},
    to_host,
};
use crate::js_glue::{Js, JsResult, Type, session::freeze, sync_policy::overlay};
use serde_json::{Value, json};
use std::{cell::Cell, slice::from_ref};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let facts = js.get_static(args, "0")?;
    let dependencies = js.get_static(args, "1")?;
    let state = js.get_static(args, "2")?;
    let hooks = js.get_static(args, "3")?;
    let supplied = js.get_static(&dependencies, "context")?;
    let port = fallback(js, js.opt_get_static(&supplied, "observation")?, || {
        fallback(js, js.get_static(&dependencies, "observation")?, || {
            js.get_static(&hooks, "NOOP_OBSERVATION_PORT")
        })
    })?;
    let resource = fallback(js, js.opt_get_static(&supplied, "resource")?, || {
        fallback(js, js.get_static(&dependencies, "resource")?, || {
            js.get_static(&hooks, "anonymous")
        })
    })?;
    let scope = fallback(js, js.opt_get_static(&supplied, "scope")?, || {
        hook(js, &hooks, "createObservationRunScope", &[])
    })?;
    let run_id = js.opt_get(&js.opt_get_static(&supplied, "correlation")?, "runId")?;
    let run_id = if js.string_units(&run_id).is_some_and(|length| length > 0.0) {
        run_id
    } else {
        hook(js, &hooks, "createOperationId", &[])?
    };
    let inactive = hook(js, &hooks, "isInactiveObservationPort", from_ref(&port))?;
    let inactive = js.truthy(&inactive)
        && !(js.truthy(&port) && js.type_of(&port) == Type::Object && js.has(&port, "diagnostics")?);
    let queue = local::Queue::default();
    let hooks = local::install(js, hooks, (&port, &resource, &supplied), &queue)?;
    let owner = Observer {
        local: queue,
        js,
        hooks,
        scope,
        supplied,
        resource,
        state,
        run_id,
        port,
        inactive,
    };
    owner.call(facts)
}

fn fallback<J: Js>(js: J, value: J::Value, default: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    if js.nullish(&value) { default() } else { Ok(value) }
}

fn timestamp<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.new_instance("Date", &[])?, "toISOString", &[])
}

#[derive(Clone)]
struct Observer<J: Js> {
    local: local::Queue,
    hooks: J::Value,
    inactive: bool,
    scope: J::Value,
    js: J,
    supplied: J::Value,
    port: J::Value,
    resource: J::Value,
    run_id: J::Value,
    state: J::Value,
}

impl<J: Js> Observer<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        hook(self.js, &self.hooks, key, args)
    }

    fn state(&self, action: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.state, &js.undefined(), &[js.string(action), value])
    }

    fn monotonic(&self) -> JsResult<J> {
        self.js.call(&self.scope, "monotonicMs", &[])
    }

    fn noop(&self) -> JsResult<J, bool> {
        let js = self.js;
        let noop = js.get_static(&self.hooks, "NOOP_OBSERVATION_PORT")?;
        Ok(js.equal(&self.port, &noop))
    }

    fn call(&self, facts: J::Value) -> JsResult<J> {
        let js = self.js;
        let call_id = self.hook("createOperationId", &[])?;
        let supplied = js.opt_get(&self.supplied.clone(), "correlation")?;
        let parent = policy(js, "embeddingObservationParent", &Value::Null, |key, _| {
            scalar(js, js.opt_get(&supplied, key)?)
        })?;
        let parent = if parent.is_null() {
            js.undefined()
        } else {
            let parent = to_host(js, &parent)?;
            js.copy_defined(&parent, &supplied, &["conversationId", "turnId", "sessionId"])?;
            freeze(js, parent)?
        };
        let correlation = js.record_static(&[("modelCallId", call_id.clone())])?;
        if !js.is_undefined(&parent) {
            js.copy_defined(&correlation, &parent, &["conversationId", "sessionId"])?;
        }
        let call = self.open("call", facts, (correlation, parent))?;
        let correlation = call.correlation()?;
        let context = self.context(correlation.clone())?;
        let begin = self.batch_factory((call_id, correlation), &context)?;
        // This closure is the span's only terminal capability. Keep its
        // once flag here instead of allocating a host slot and re-entering
        // the embedding state binding to claim it on each end.
        let ended = Cell::new(false);
        let end = call.terminal([], move |span, [], [raw, _]| {
            let error = js.get_static(&raw, "error")?;
            let terminal = js.object()?;
            js.copy_except(&terminal, &raw, &["error"])?;
            if !ended.replace(true) {
                span.end(js.get_static(&terminal, "status")?, terminal, error)?;
            }
            Ok(js.undefined())
        })?;
        freeze(
            js,
            js.record_static(&[("context", context), ("beginBatch", begin), ("end", end)])?,
        )
    }

    fn context(&self, correlation: J::Value) -> JsResult<J> {
        let js = self.js;
        let view = js.record_static(&[
            ("observation", self.port.clone()),
            ("resource", self.resource.clone()),
            ("correlation", correlation.clone()),
            ("scope", self.scope.clone()),
        ])?;
        let supplied = self.supplied.clone();
        if !js.nullish(&supplied) {
            js.copy_defined(
                &view,
                &supplied,
                &["logger", "declareProviderAttemptAccounting", "recordProviderRetry"],
            )?;
        }
        let start = fallback(js, js.opt_get_static(&supplied, "startProviderAttempt")?, || {
            self.attempt_callback(correlation)
        })?;
        js.define(&view, "startProviderAttempt", &start)?;
        freeze(js, view)
    }

    fn begin(
        &self,
        kind: &'static str,
        facts: J::Value,
        (correlation, parent): (J::Value, J::Value),
    ) -> JsResult<J, Span<J>> {
        let js = self.js;
        let name = js.string(span_name(kind));
        let input = self.hook(
            "sampleSpan",
            &[self.scope.clone(), name.clone(), self.run_id.clone(), correlation],
        )?;
        // A custom openSpan receives a mutable input. Retain the clock
        // readings before making that call.
        let started_at = js.get_static(&input, "startedAt")?;
        let start = js.get_static(&input, "monotonicMs")?;
        set_defined(js, &input, "parent", parent)?;
        let (span, receiver, end) = self.open_span(&input)?;
        Ok(Span {
            js,
            observer: self.clone(),
            kind,
            facts,
            span,
            receiver,
            end,
            start,
            started_at,
        })
    }

    fn open(&self, kind: &'static str, facts: J::Value, links: (J::Value, J::Value)) -> JsResult<J, Span<J>> {
        let js = self.js;
        let span = self.begin(kind, facts.clone(), links)?;
        if self.inactive {
            span.advance_sequence()?;
            return Ok(span);
        }
        let payload = {
            let result = policy(
                js,
                "embeddingObservationStart",
                &json!({"kind":kind,"facts":from_host(js, facts.clone())?}),
                |_, _| Ok(Value::Null),
            )?;
            to_host(js, &result)?
        };
        if js.has(&facts, "estimatedTokens")? && js.type_of(&js.get_static(&facts, "estimatedTokens")?) == Type::Number
        {
            js.set_static(&payload, "estimatedTokens", &js.get_static(&facts, "estimatedTokens")?)?;
        }
        span.capture("start", payload, span.correlation()?)?;
        Ok(span)
    }
}

fn span_name(kind: &str) -> &'static str {
    match kind {
        "call" => "sdk.embedding.call",
        "batch" => "sdk.embedding.batch",
        _ => "sdk.provider.attempt",
    }
}

struct Span<J: Js> {
    observer: Observer<J>,
    js: J,
    kind: &'static str,
    facts: J::Value,
    span: J::Value,
    receiver: J::Value,
    end: J::Value,
    start: J::Value,
    started_at: J::Value,
}

impl<J: Js> Span<J> {
    fn correlation(&self) -> JsResult<J> {
        self.js.get_object_static(&self.span, "correlation")
    }

    fn batch(self) -> JsResult<J> {
        let js = self.js;
        let observer = &self.observer;
        let context = observer.context(self.correlation()?)?;
        // Claim before sampling the clock. A reentrant end must not emit twice.
        let ended = Cell::new(false);
        let end = self.terminal([], move |span, [], [status, error]| {
            if !ended.replace(true) {
                span.end(status, js.object()?, error)?;
            }
            Ok(js.undefined())
        })?;
        freeze(js, js.record_static(&[("context", context), ("end", end)])?)
    }

    // No event is visible at an inactive port, but later active observers
    // share this scope. Keep the same sequence and monotonic clock effects.
    fn advance_sequence(&self) -> JsResult<J, ()> {
        let observer = &self.observer;
        let advance = || {
            self.js.call(&observer.scope, "nextSequence", &[])?;
            observer.monotonic()
        };
        if let Err(error) = advance() {
            self.js.caught(error)?;
        }
        Ok(())
    }

    fn capture(&self, phase: &str, data: J::Value, correlation: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let observer = &self.observer;
        let deliver = || {
            if observer.queue_span(span_name(self.kind), phase, (&data, &correlation))? {
                return Ok(js.undefined());
            }
            observer.hook(
                "sampleEvent",
                &[
                    observer.scope.clone(),
                    observer.port.clone(),
                    observer.supplied.clone(),
                    observer.resource.clone(),
                    js.string(span_name(self.kind)),
                    js.string(phase),
                    correlation,
                    data,
                ],
            )
        };
        if let Err(error) = deliver() {
            js.caught(error)?;
        }
        Ok(())
    }

    fn end(&self, status: J::Value, terminal: J::Value, error: J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let observer = &self.observer;
        let ended = timestamp(js)?;
        let end = observer.monotonic()?;
        js.invoke(&self.end, &self.receiver, &[status.clone(), ended.clone(), end.clone()])?;
        let kind = js.string(self.kind);
        let payload = if observer.inactive {
            self.advance_sequence()?;
            return Ok((ended, js.undefined()));
        } else {
            // All terminal records are freshly constructed in this module,
            // including the detached call end record. User inputs never
            // receive these writes.
            let body = terminal.clone();
            js.set_static(&body, "status", &status)?;
            if !js.is_undefined(&error) {
                js.set_static(&body, "error", &observer.hook("safeEmbeddingFailure", &[error])?)?;
            }
            let input = js.record_static(&[
                ("kind", kind),
                ("facts", self.facts.clone()),
                ("start", self.start.clone()),
                ("end", end),
                ("terminal", body),
            ])?;
            let value = policy(js, "embeddingObservationEnd", &from_host(js, input)?, |_, _| {
                Ok(Value::Null)
            })?;
            to_host(js, &value)?
        };
        let request_id = js.get_static(&terminal, "providerRequestId")?;
        let correlation = self.correlation()?;
        let correlation = if js.is_undefined(&request_id) {
            correlation
        } else {
            let correlation = overlay(js, correlation)?;
            js.set_static(&correlation, "providerRequestId", &request_id)?;
            observer.hook("deepFreeze", &[correlation])?
        };
        self.capture("end", payload.clone(), correlation)?;
        Ok((ended, payload))
    }
}
