//! Run delivery projection shared by the JS bindings and Cargo consumers.

mod errors;
pub(crate) mod format;
mod rows;

use crate::accounting::MAX_SAFE_INTEGER;

#[cfg(feature = "js-glue")]
pub(crate) use format::delivery_packet;
pub use format::{InvalidDeliveryData, prepare_terminal};
pub(crate) use format::{safe_record_error, terminal_errors};

pub const STATUSES: &[&str] = &["success", "error", "aborted", "rejected", "unknown"];
pub const COUNTERS: &[&str] = &[
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];
pub const COVERAGE_KEYS: &[&str] = &[
    "logicalCalls",
    "attempts",
    "complete",
    "partial",
    "estimated",
    "missing",
    "notApplicable",
    "possiblyBilledAttemptsWithoutUsage",
];
const COUNT_KEYS: &[&str] = &["total", "success", "error", "aborted", "rejected", "unknown"];
use super::operation_kinds::OPERATION_KINDS;
const MAX_CALLS: u32 = 4096;
const MAX_ATTEMPTS: u32 = 4096;
const MAX_ERRORS: u32 = 1024;
const MAX_SOURCES: u32 = 128;
const MAX_BYTES: f64 = 2_097_152.0;

pub(crate) trait Data: Copy {
    type Value: Clone;
    type Error;

    fn invalid(self) -> Self::Error;
    fn invalid_text(self) -> Self::Error {
        self.invalid()
    }
    fn object(self, value: &Self::Value) -> Result<(), Self::Error>;
    fn own(self, value: &Self::Value, key: &str, required: bool) -> Result<Self::Value, Self::Error>;
    fn get(self, value: &Self::Value, key: &str) -> Result<Self::Value, Self::Error>;
    fn values(self, value: &Self::Value, limit: u32) -> Result<Vec<Self::Value>, Self::Error>;
    fn loose_values(self, value: &Self::Value) -> Result<Vec<Self::Value>, Self::Error>;
    fn record(self, fields: Vec<(&str, Self::Value)>) -> Result<Self::Value, Self::Error>;
    fn array(self, values: Vec<Self::Value>) -> Result<Self::Value, Self::Error>;
    fn undefined(self, value: &Self::Value) -> bool;
    fn nullish(self, value: &Self::Value) -> bool;
    fn identity_key(self, value: &Self::Value) -> Result<String, Self::Error>;
    fn equal(self, left: &Self::Value, right: &Self::Value) -> bool;
    fn string(self, text: &str) -> Self::Value;
    fn text(self, value: &Self::Value) -> Option<String>;
    fn number(self, value: &Self::Value) -> Option<f64>;
    fn boolean(self, value: &Self::Value) -> bool;
    fn bytes(self, value: &Self::Value) -> Result<f64, Self::Error>;
}

type ResultOf<D, T = <D as Data>::Value> = Result<T, <D as Data>::Error>;

#[derive(Clone, Copy)]
pub(crate) struct Projection<D>(pub D);

#[derive(Clone, Copy)]
pub(crate) enum Field<'a> {
    Count,
    Duration,
    Flag,
    Choice(&'a [&'a str]),
    Identity,
    Model,
    Timestamp,
    Span,
    Counters,
    Coverage,
    Delivery,
    SafeError,
}

impl<D: Data> Projection<D> {
    pub fn validate(self, field: Field<'_>, value: D::Value) -> ResultOf<D> {
        let d = self.0;
        let text = || d.text(&value);
        let num = || d.number(&value);
        let valid = match field {
            Field::Count => num().is_some_and(|n| (0.0..=MAX_SAFE_INTEGER).contains(&n) && n.fract() == 0.0),
            Field::Duration => num().is_some_and(|n| n.is_finite() && n >= 0.0),
            Field::Flag => d.boolean(&value),
            Field::Choice(choices) => text().is_some_and(|s| choices.contains(&s.as_str())),
            Field::Identity => return self.bounded(value, 256),
            Field::Model => return self.bounded(value, 1024),
            Field::Timestamp => {
                let text = text()
                    .filter(|s| format::bounded(s, 32))
                    .ok_or_else(|| d.invalid_text())?;
                format::timestamp(&text)
            }
            Field::Span => text().is_some_and(|s| format::id(&s, 16)),
            Field::Counters => return self.counters(&value),
            Field::Coverage => return self.numeric_fields(&value, COVERAGE_KEYS),
            Field::Delivery => return self.delivery(&value),
            Field::SafeError => return self.safe_error(&value),
        };
        if valid { Ok(value) } else { Err(d.invalid()) }
    }

    fn bounded(self, value: D::Value, limit: usize) -> ResultOf<D> {
        if self.0.text(&value).is_some_and(|text| format::bounded(&text, limit)) {
            Ok(value)
        } else {
            Err(self.0.invalid_text())
        }
    }

    pub fn numeric_fields(self, source: &D::Value, keys: &[&str]) -> ResultOf<D> {
        self.0.object(source)?;
        let mut fields = Vec::with_capacity(keys.len());
        for &key in keys {
            fields.push((key, self.read(source, key, Field::Count)?));
        }
        self.0.record(fields)
    }

    pub(crate) fn code(self, value: &D::Value) -> D::Value {
        if self.0.text(value).is_some_and(|s| format::safe_code(&s)) {
            value.clone()
        } else {
            self.0.string("OPERATION_FAILED")
        }
    }

    fn read(self, source: &D::Value, key: &str, field: Field<'_>) -> ResultOf<D> {
        self.validate(field, self.0.own(source, key, true)?)
    }

    fn copy<'a>(
        self,
        out: &mut Vec<(&'a str, D::Value)>,
        source: &D::Value,
        fields: &[(&'a str, Field<'_>, bool)],
    ) -> ResultOf<D, ()> {
        for &(key, field, required) in fields {
            let value = self.0.own(source, key, required)?;
            if required || !self.0.undefined(&value) {
                out.push((key, self.validate(field, value)?));
            }
        }
        Ok(())
    }

    fn unique(self, rows: &[D::Value], key: &str) -> ResultOf<D, ()> {
        // Text can contain lone UTF-16 surrogates in JS, so use the host's lossless identity keys.
        let mut seen = std::collections::HashSet::with_capacity(rows.len());
        for row in rows {
            if !seen.insert(self.0.identity_key(&self.0.get(row, key)?)?) {
                return Err(self.0.invalid());
            }
        }
        Ok(())
    }

    pub fn terminal(self, input: &D::Value, sources: &D::Value) -> ResultOf<D, (D::Value, f64)> {
        use Field::{Choice, Duration, Identity, Timestamp};
        let d = self.0;
        d.object(input)?;
        let run_id = self.read(input, "runId", Identity)?;
        let trace_id = d.own(input, "traceId", true)?;
        if !d.text(&trace_id).is_some_and(|s| format::id(&s, 32)) {
            return Err(d.invalid());
        }
        let usage = self.usage(&d.own(input, "usage", true)?)?;
        let calls = self.calls(input, &run_id, &trace_id)?;
        let counts = self.operation_counts(&d.own(input, "operationCounts", true)?)?;
        let sources = self.sources(sources)?;
        let coverage = d.get(&usage, "coverage")?;
        let billed = d.get(&coverage, "possiblyBilledAttemptsWithoutUsage")?;
        let errors = d.values(&d.own(input, "errors", true)?, MAX_ERRORS)?;
        let errors = self.project_errors(errors, &calls, (&coverage, &billed, f64::from(MAX_ERRORS)))?;
        let mut fields = vec![
            ("kind", d.string("run-terminal-record")),
            ("runId", run_id),
            ("traceId", trace_id),
        ];
        self.copy(
            &mut fields,
            input,
            &[
                ("startedAt", Timestamp, true),
                ("endedAt", Timestamp, true),
                ("durationMs", Duration, true),
                ("status", Choice(STATUSES), true),
            ],
        )?;
        fields.extend([
            ("usage", usage),
            ("modelCalls", d.array(calls)?),
            ("operationCounts", counts),
            ("toolSourceSnapshots", sources),
            ("errors", errors),
        ]);
        let record = d.record(fields)?;
        let bytes = d.bytes(&record)?;
        if bytes > MAX_BYTES {
            Err(d.invalid())
        } else {
            Ok((record, bytes))
        }
    }

    fn calls(self, input: &D::Value, run: &D::Value, trace: &D::Value) -> ResultOf<D, Vec<D::Value>> {
        let d = self.0;
        let mut used = 0.0;
        let mut calls = Vec::new();
        for value in d.values(&d.own(input, "modelCalls", true)?, MAX_CALLS)? {
            let call = self.model_call(&value, [run, trace], MAX_BYTES - used)?;
            used += d.bytes(&call)?;
            if used > MAX_BYTES {
                return Err(d.invalid());
            }
            calls.push(call);
        }
        self.unique(&calls, "modelCallId")?;
        Ok(calls)
    }

    fn operation_counts(self, source: &D::Value) -> ResultOf<D> {
        let d = self.0;
        d.object(source)?;
        let mut fields = Vec::with_capacity(OPERATION_KINDS.len());
        for kind in OPERATION_KINDS {
            fields.push((kind, self.numeric_fields(&d.own(source, kind, true)?, COUNT_KEYS)?));
        }
        d.record(fields)
    }

    fn sources(self, source: &D::Value) -> ResultOf<D> {
        let d = self.0;
        let mut sources = Vec::new();
        for row in d.values(source, MAX_SOURCES)? {
            d.object(&row)?;
            sources.push(d.record(vec![
                ("sourceId", self.read(&row, "sourceId", Field::Identity)?),
                ("revision", self.read(&row, "revision", Field::Identity)?),
            ])?);
        }
        self.unique(&sources, "sourceId")?;
        d.array(sources)
    }
}
