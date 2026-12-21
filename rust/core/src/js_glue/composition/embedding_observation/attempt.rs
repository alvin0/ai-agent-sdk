use super::{Observer, Span, timestamp};
use crate::js_glue::{
    Js, JsResult, Type,
    host_batch::{self, Fact},
    promise::adopt,
    session::freeze,
    sync_policy::overlay,
    usage,
};

impl<J: Js> Observer<J> {
    pub(super) fn batch_factory(
        &self,
        (call_id, correlation): (J::Value, J::Value),
        context: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let writer = js.get_static(&hooks, "localWriter")?;
        if !js.is_undefined(&writer) {
            return self.bind([context.clone(), writer], |owner, [context, writer], [facts, _]| {
                owner.local_batch(context, writer, facts)
            });
        }
        self.bind([call_id, correlation], |observer, [id, parent], [facts, _]| {
            let correlation = observer.js.record_static(&[("modelCallId", id)])?;
            observer.open("batch", facts, (correlation, parent))?.batch()
        })
    }

    pub(super) fn attempt_callback(&self, correlation: J::Value) -> JsResult<J> {
        self.bind([correlation], |observer, [parent], [input, _]| {
            adopt(observer.js, || observer.start_attempt(parent, &input))
        })
    }

    fn usage(&self, input: J::Value) -> JsResult<J, (J::Value, &'static str)> {
        use crate::observation::constants::COUNTER_KEYS;
        let js = self.js;
        let batch = js.get_static(&self.hooks, "hostBatch")?;
        let row = if js.is_undefined(&batch) || js.type_of(&input) != Type::Object {
            usage::row(js, &input)?
        } else {
            host_batch::read(js, &batch, &input, (COUNTER_KEYS, true))?
                .facts
                .map(|fact| match fact {
                    Fact::Undefined => usage::MISSING,
                    Fact::Number(n) if n != usage::MISSING => n,
                    _ => f64::NAN,
                })
        };
        let values = crate::accounting::validate_usage_counters(&row, true);
        let flags = values[8];
        Ok((
            usage::counters(js, &values, usage::has_flag(flags, 4.0))?,
            if usage::has_flag(flags, 1.0) {
                "complete"
            } else if values.iter().take(6).any(|n| *n != usage::MISSING) {
                "partial"
            } else {
                "missing"
            },
        ))
    }

    fn start_attempt(&self, parent: J::Value, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let number = self.state("attempt", js.undefined())?;
        let id = self.hook("createOperationId", &[])?;
        let correlation = js.record_static(&[("attemptId", id.clone())])?;
        js.copy_defined(&correlation, &parent, &["modelCallId"])?;
        let span = self.begin("attempt", input.clone(), (correlation, parent))?;
        let start = js.record_static(&[
            ("provider", js.get_static(input, "provider")?),
            ("model", js.get_static(input, "model")?),
            ("attemptNumber", number.clone()),
            ("method", js.get_static(input, "method")?),
            ("origin", js.get_static(input, "origin")?),
            ("dispatchState", js.string("not-sent")),
        ])?;
        if self.inactive {
            span.advance_sequence()?;
        } else {
            span.capture("start", start, span.correlation()?)?;
        }
        // An exposed report can retain arbitrary caller-owned errors.
        // Keep only that identity in a GC-traced register across calls.
        let end = span.terminal(
            [id.clone(), number.clone(), js.object()?],
            move |span, [id, number, slot], [input, _]| {
                let report = js.get_object_static(&slot, "report")?;
                if !js.is_undefined(&report) {
                    return Ok(report);
                }
                let report = span.attempt_report(input, (id, number))?;
                js.set_static(&slot, "report", &report)?;
                Ok(report)
            },
        )?;
        freeze(
            js,
            js.record_static(&[
                ("attemptId", id),
                ("attemptNumber", number),
                ("traceparent", js.get_object_static(&span.span, "traceparent")?),
                ("end", end),
            ])?,
        )
    }
}

impl<J: Js> Span<J> {
    fn event_correlation(&self, terminal: &J::Value, correlation: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&js.get_static(terminal, "providerRequestId")?) {
            return Ok(correlation.clone());
        }
        let copy = overlay(js, correlation.clone())?;
        js.set_static(
            &copy,
            "providerRequestId",
            &js.get_static(terminal, "providerRequestId")?,
        )?;
        self.observer.hook("deepFreeze", &[copy])
    }

    fn event_body(
        &self,
        terminal: &J::Value,
        (duration, coverage, reported): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let mut fields = vec![
            ("status", js.get_static(terminal, "status")?),
            ("durationMs", duration),
            ("origin", js.get_static(&self.facts, "origin")?),
            ("dispatchState", js.get_static(terminal, "dispatchState")?),
            ("coverage", coverage),
            ("reported", overlay(js, reported)?),
        ];
        for key in ["httpStatus", "providerRequestId"] {
            if !js.is_undefined(&js.get_static(terminal, key)?) {
                fields.push((key, js.get_static(terminal, key)?));
            }
        }
        if !js.is_undefined(&js.get_static(terminal, "error")?) {
            fields.push(("error", overlay(js, js.get_static(terminal, "error")?)?));
        }
        js.record_static(&fields)
    }

    fn attempt_report(&self, terminal: J::Value, (id, number): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let observer = &self.observer;
        let ended = timestamp(js)?;
        let end = observer.monotonic()?;
        let (reported, quality) = observer.usage(js.get_static(&terminal, "reported")?)?;
        let sent = js.get_static(&terminal, "dispatchState")?;
        let coverage = if js.equal(&sent, &js.string("not-sent")) {
            "not-applicable"
        } else {
            quality
        };
        let elapsed = js.numeric(&end).unwrap_or(f64::NAN) - js.numeric(&self.start).unwrap_or(f64::NAN);
        let duration = if elapsed.is_nan() { elapsed } else { elapsed.max(0.0) };
        let status = js.get_static(&terminal, "status")?;
        js.invoke(&self.end, &self.receiver, &[status, ended.clone(), end])?;
        let correlation = self.correlation()?;
        let event_correlation = self.event_correlation(&terminal, &correlation)?;
        let duration = js.number(duration);
        let coverage = js.string(coverage);
        let payload = self.event_body(&terminal, (duration.clone(), coverage.clone(), reported.clone()))?;
        if observer.inactive {
            self.advance_sequence()?;
        } else {
            self.capture("end", payload, event_correlation)?;
        }
        // A user capture may mutate the terminal or the original request.
        // Replay the report reads only after that effect has returned.
        let mut fields = vec![
            ("attemptId", id),
            ("spanId", js.get_object_static(&correlation, "spanId")?),
            ("attemptNumber", number),
            ("status", js.get_static(&terminal, "status")?),
            ("startedAt", self.started_at.clone()),
            ("endedAt", ended),
            ("durationMs", duration),
            ("dispatchState", js.get_static(&terminal, "dispatchState")?),
            ("coverage", coverage),
            ("reported", reported),
            ("origin", js.get_static(&self.facts, "origin")?),
        ];
        for key in ["httpStatus", "providerRequestId", "error"] {
            if !js.is_undefined(&js.get_static(&terminal, key)?) {
                fields.push((key, js.get_static(&terminal, key)?));
            }
        }
        let report = js.record_static(&fields)?;
        observer.hook("deepFreeze", &[report])
    }
}
