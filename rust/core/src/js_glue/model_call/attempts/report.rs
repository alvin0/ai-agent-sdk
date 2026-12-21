use super::{Attempts, Entry, timestamp};
use crate::{
    js_glue::{Js, JsResult},
    runtime::policy::call_first_output_ms,
};

struct Terminal<'a, J: Js> {
    input: &'a J::Value,
    span: J::Value,
    ended: J::Value,
    entry: Entry,
    duration: f64,
    reported: J::Value,
    coverage: J::Value,
    error: J::Value,
}

impl<J: Js> Attempts<J> {
    pub(super) fn reported(&self) -> JsResult<J> {
        let js = self.js;
        let values = self.ledger.borrow().reports.clone();
        let rows = values
            .into_iter()
            .map(|number| self.with_stream_usage(number, self.state(&format!("report{number}"))?))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.array(&rows)
    }

    pub(super) fn unsettled(&self, ended: &J::Value, now: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reports = self.reported()?;
        for entry in self.active() {
            let row = self.state(&format!("row{}", entry.number))?;
            let span = js.get(&row, "attemptSpan")?;
            let report = js.record(&[
                ("attemptId", js.get(&row, "attemptId")?),
                ("attemptNumber", js.get(&row, "attemptNumber")?),
                ("spanId", js.get(&js.get(&span, "correlation")?, "spanId")?),
                ("startedAt", js.get(&row, "attemptStartedAt")?),
                ("endedAt", ended.clone()),
                ("durationMs", js.number(self.duration(entry, now))),
                ("status", js.string("unknown")),
                ("dispatchState", js.string("unknown")),
                ("coverage", js.string("missing")),
                ("reported", js.object()?),
                ("origin", js.get(&js.get(&row, "attemptInput")?, "origin")?),
            ])?;
            js.call(&reports, "push", &[self.with_stream_usage(entry.number, report)?])?;
        }
        Ok(reports)
    }

    fn with_stream_usage(&self, number: f64, report: J::Value) -> JsResult<J> {
        let js = self.js;
        if !self.ledger.borrow().usage.contains(&number.to_bits()) {
            return Ok(report);
        }
        let usage = self.state(&format!("usage{number}"))?;
        let invalid = self.number_at(&js.get(&usage, "invalidFields")?, "length")? > 0.0
            || js.truthy(&js.get(&usage, "overflow")?);
        let merged = js.object()?;
        js.spread(&merged, js.get(&usage, "reported")?)?;
        js.spread(&merged, js.get(&report, "reported")?)?;
        let validated = self.hook("validateUsageCounters", &[merged, js.boolean(!invalid)])?;
        let error = self.hook("invalidAttemptUsage", &[usage])?;
        let error = if js.nullish(&error) {
            self.hook("invalidAttemptUsage", std::slice::from_ref(&validated))?
        } else {
            error
        };
        let result = js.object()?;
        js.spread(&result, report.clone())?;
        let reported = js.get(&validated, "reported")?;
        let coverage = self.hook(
            "supplementedCoverage",
            &[
                js.get(&report, "coverage")?,
                js.boolean(!js.is_undefined(&error)),
                reported.clone(),
            ],
        )?;
        js.set(&result, "reported", &reported)?;
        js.set(&result, "coverage", &coverage)?;
        if !js.is_undefined(&error) {
            let existing = js.get(&report, "error")?;
            js.set(&result, "error", if js.nullish(&existing) { &error } else { &existing })?;
        }
        Ok(result)
    }

    pub(super) fn end(&self, ordinal: &J::Value, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let number = js.numeric(ordinal).unwrap_or(f64::NAN);
        let entry = self.ledger.borrow_mut().begin_close(number);
        let Some(entry) = entry else {
            if self.ledger.borrow().reports.contains(&number) {
                return self.state(&format!("report{number}"));
            }
            return Err(js.error("Error", "Unknown provider attempt"));
        };
        let row = &self.state(&format!("row{number}"))?;
        let ended = timestamp(js)?;
        let now = self.hook("nowMonotonic", &[])?;
        let [coverage, reported, invalid] = super::super::counters::close(js, input)?;
        let error = js.get(input, "error")?;
        let terminal = Terminal::<J> {
            input,
            span: js.get(row, "attemptSpan")?,
            ended,
            entry,
            duration: self.duration(entry, &now),
            reported,
            coverage,
            error: if js.nullish(&error) { invalid } else { error },
        };
        js.call(
            &terminal.span,
            "end",
            &[
                js.get(input, "status")?,
                terminal.ended.clone(),
                self.scope("monotonicMs")?,
            ],
        )?;
        self.capture_end(row, &terminal)?;
        let report = self.make_report(row, &terminal)?;
        // Only opaque handles to GC-owned values are rooted on the receiver.
        js.set(&self.state, &format!("report{number}"), &report)?;
        self.ledger.borrow_mut().finish(number);
        js.set(&self.state, &format!("row{number}"), &js.undefined())?;
        Ok(report)
    }

    fn make_report(&self, row: &J::Value, end: &Terminal<J>) -> JsResult<J> {
        let js = self.js;
        let first = if let Some(first) = end.entry.first {
            let started = end.entry.started;
            js.number(call_first_output_ms(started, first, end.duration))
        } else {
            js.undefined()
        };
        self.hook(
            "attemptReport",
            &[
                end.input.clone(),
                row.clone(),
                end.ended.clone(),
                js.number(end.duration),
                first,
                end.coverage.clone(),
                end.reported.clone(),
                end.error.clone(),
            ],
        )
    }

    fn capture_end(&self, row: &J::Value, end: &Terminal<J>) -> JsResult<J, ()> {
        let js = self.js;
        let (input, span) = (end.input, &end.span);
        let correlation = if js.is_undefined(&js.get(input, "providerRequestId")?) {
            js.get(span, "correlation")?
        } else {
            let correlation = js.object()?;
            js.spread(&correlation, js.get(span, "correlation")?)?;
            js.set(&correlation, "providerRequestId", &js.get(input, "providerRequestId")?)?;
            self.hook("deepFreeze", &[correlation])?
        };
        let event = self.hook(
            "attemptEnd",
            &[
                input.clone(),
                self.host.clone(),
                self.hook("createOperationId", &[])?,
                correlation,
                row.clone(),
                end.ended.clone(),
                js.number(end.duration),
                end.coverage.clone(),
                end.reported.clone(),
                end.error.clone(),
            ],
        )?;
        js.call_static(&self.host, "capture", &[event])?;
        Ok(())
    }
}
