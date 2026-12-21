use super::{COUNTERS, Data, Field::*, MAX_ATTEMPTS, Projection, ResultOf, STATUSES, format};

const COVERAGE: &[&str] = &["complete", "partial", "estimated", "missing", "not-applicable"];
const DISPATCH: &[&str] = &["not-sent", "sent", "unknown"];
const BOUNDARIES: &[&str] = &["none", "local-durable", "remote-acknowledged"];

impl<D: Data> Projection<D> {
    pub(super) fn counters(self, source: &D::Value) -> ResultOf<D> {
        self.0.object(source)?;
        let mut fields = Vec::new();
        for &key in COUNTERS {
            self.copy(&mut fields, source, &[(key, Count, false)])?;
        }
        self.0.record(fields)
    }

    pub(crate) fn safe_error(self, source: &D::Value) -> ResultOf<D> {
        let d = self.0;
        d.object(source)?;
        let mut fields = vec![
            ("type", d.string("Error")),
            ("message", d.string("Agent operation failed")),
            ("code", self.code(&d.own(source, "code", false)?)),
        ];
        self.copy(
            &mut fields,
            source,
            &[("retryable", Flag, false), ("status", Count, false)],
        )?;
        d.record(fields)
    }

    pub(crate) fn usage(self, source: &D::Value) -> ResultOf<D> {
        self.0.object(source)?;
        let mut fields = Vec::new();
        self.copy(
            &mut fields,
            source,
            &[
                ("reported", Counters, true),
                ("estimated", Counters, false),
                ("budgetTokens", Count, false),
                ("coverage", Coverage, true),
                ("authoritative", Flag, true),
            ],
        )?;
        self.0.record(fields)
    }

    pub(crate) fn delivery(self, source: &D::Value) -> ResultOf<D> {
        self.0.object(source)?;
        let mut fields = Vec::new();
        self.copy(
            &mut fields,
            source,
            &[
                ("mode", Choice(&["operational", "reliable", "audit"]), true),
                ("requiredBoundary", Choice(BOUNDARIES), true),
                ("reachedBoundary", Choice(BOUNDARIES), true),
                ("complete", Flag, true),
                ("acceptedCritical", Count, true),
                ("rejectedCritical", Count, true),
                ("pendingCritical", Count, true),
                ("lastFailure", SafeError, false),
            ],
        )?;
        self.0.record(fields)
    }

    fn timing(self, fields: &mut Vec<(&'static str, D::Value)>, source: &D::Value) -> ResultOf<D, ()> {
        let d = self.0;
        let duration = self.read(source, "durationMs", Duration)?;
        let first = d.own(source, "firstOutputMs", false)?;
        let first = if d.undefined(&first) {
            None
        } else {
            Some(self.validate(Duration, first)?)
        };
        if first
            .as_ref()
            .and_then(|value| d.number(value))
            .zip(d.number(&duration))
            .is_some_and(|(a, b)| a > b)
        {
            return Err(d.invalid());
        }
        fields.push(("durationMs", duration));
        fields.extend(first.map(|value| ("firstOutputMs", value)));
        Ok(())
    }

    fn attempt(self, source: &D::Value) -> ResultOf<D> {
        let d = self.0;
        d.object(source)?;
        let number = self.read(source, "attemptNumber", Count)?;
        if d.number(&number) == Some(0.0) {
            return Err(d.invalid());
        }
        let mut fields = vec![
            ("attemptId", self.read(source, "attemptId", Identity)?),
            ("spanId", self.read(source, "spanId", Span)?),
            ("attemptNumber", number),
        ];
        self.copy(
            &mut fields,
            source,
            &[
                ("status", Choice(STATUSES), true),
                ("startedAt", Timestamp, true),
                ("endedAt", Timestamp, true),
            ],
        )?;
        self.timing(&mut fields, source)?;
        self.copy(
            &mut fields,
            source,
            &[
                ("dispatchState", Choice(DISPATCH), true),
                ("coverage", Choice(COVERAGE), true),
                ("reported", Counters, true),
                ("estimated", Counters, false),
                ("origin", Identity, false),
                ("httpStatus", Count, false),
                ("providerRequestId", Identity, false),
                ("error", SafeError, false),
            ],
        )?;
        d.record(fields)
    }

    pub(crate) fn model_call(self, source: &D::Value, [run, trace]: [&D::Value; 2], bytes: f64) -> ResultOf<D> {
        let d = self.0;
        d.object(source)?;
        if !d.equal(&d.own(source, "runId", true)?, run) || !d.equal(&d.own(source, "traceId", true)?, trace) {
            return Err(d.invalid());
        }
        let attempts = self.attempts(source, bytes)?;
        if !d.text(trace).is_some_and(|s| format::id(&s, 32)) {
            return Err(d.invalid());
        }
        let mut fields = vec![("runId", run.clone()), ("traceId", trace.clone())];
        self.copy(
            &mut fields,
            source,
            &[
                ("modelCallId", Identity, true),
                ("spanId", Span, true),
                ("provider", Identity, true),
                ("providerFamily", Identity, false),
                ("providerPluginId", Identity, false),
                ("model", Model, true),
                ("status", Choice(STATUSES), true),
                ("startedAt", Timestamp, true),
                ("endedAt", Timestamp, true),
            ],
        )?;
        self.timing(&mut fields, source)?;
        self.copy(
            &mut fields,
            source,
            &[
                ("finishReason", Identity, false),
                ("dispatchState", Choice(DISPATCH), false),
                ("coverage", Choice(COVERAGE), true),
                ("reported", Counters, true),
                ("estimated", Counters, false),
            ],
        )?;
        fields.push(("attempts", attempts));
        self.copy(
            &mut fields,
            source,
            &[
                ("possiblyBilledAttemptsWithoutUsage", Count, true),
                ("authoritative", Flag, true),
                ("delivery", Delivery, true),
                ("error", SafeError, false),
            ],
        )?;
        d.record(fields)
    }

    fn attempts(self, source: &D::Value, bytes: f64) -> ResultOf<D> {
        let d = self.0;
        let raw = d.values(&d.own(source, "attempts", true)?, MAX_ATTEMPTS)?;
        let mut attempts = Vec::with_capacity(raw.len());
        let mut used = 0.0;
        for value in raw {
            let attempt = self.attempt(&value)?;
            used += d.bytes(&attempt)?;
            if used > bytes {
                return Err(d.invalid());
            }
            attempts.push(attempt);
        }
        self.unique(&attempts, "attemptId")?;
        self.unique(&attempts, "attemptNumber")?;
        d.array(attempts)
    }
}
