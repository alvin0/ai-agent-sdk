//! Inactive-exporter HTTP accounting. The adapter owns dispatch and retries.
//! A physical attempt ends synchronously, then the model step merges all rows.
mod native;
pub use native::{AttemptLog, AttemptUsage, ReportError};
mod tally;
use super::{AttemptRecord, Coverage, DispatchState, ModelRecord, Status};
use crate::{
    accounting::UsageCounters as Counters,
    attempts::{AttemptCoverage, terminal_attempt_coverage},
    js_json_utf16,
    model::UsageCounters,
    run_engine::usage::{projected, validate},
    runtime::policy::call_first_output_ms,
};
use serde::Deserialize;
use serde_json::{Value, json};
pub(in crate::run_engine) use tally::{Settlement, Tally};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Transport {
    pub(in crate::run_engine) attempts: Vec<AttemptRecord>,
    /// One place per attempt, empty once the adapter has ended it.
    #[serde(default)]
    open: Vec<Option<OpenAttempt>>,
    /// Reservation count and terminal count when each usage chunk arrived.
    #[serde(default)]
    usage_at: Vec<(usize, usize)>,
    dispatched: bool,
    /// The adapter reports its own attempts. Without one, it sent nothing.
    #[serde(default)]
    declared: bool,
    #[serde(default)]
    pub(in crate::run_engine) retry: Retry,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum Retry {
    Normal { retryable_codes: Vec<String> },
    Always,
}

impl Retry {
    pub(in crate::run_engine) fn covers(&self, code: &str) -> bool {
        match self {
            Self::Normal { retryable_codes } => retryable_codes.iter().any(|known| known == code),
            Self::Always => true,
        }
    }
}

/// An adapter that keeps the default methods has the default policy.
impl Default for Retry {
    fn default() -> Self {
        let codes = crate::runtime::config::DEFAULT_CODES;
        Self::Normal {
            retryable_codes: codes.iter().map(|code| (*code).into()).collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moment {
    at: String,
    monotonic_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenAttempt {
    attempt_id: String,
    span_id: String,
    attempt_number: u32,
    origin: String,
    started: Moment,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    attempt_id: String,
    span_id: String,
    attempt_number: u32,
    origin: String,
    started: Moment,
    ended: Moment,
    first: Option<f64>,
    terminal: Terminal,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Terminal {
    status: Status,
    dispatch_state: DispatchState,
    reported: Option<UsageCounters>,
    usage_final: Option<bool>,
    http_status: Option<u16>,
    provider_request_id: Option<String>,
    error: Option<Value>,
}

#[derive(Default)]
struct Details {
    origin: Option<String>,
    first: Option<f64>,
    http_status: Option<u16>,
    request_id: Option<String>,
    error: Option<Value>,
}

impl Details {
    fn fields(self, start: f64, duration: f64) -> serde_json::Map<String, Value> {
        [
            ("origin", self.origin.map(Value::String)),
            (
                "firstOutputMs",
                self.first
                    .map(|first| json!(call_first_output_ms(start, first, duration))),
            ),
            ("httpStatus", self.http_status.map(Value::from)),
            ("providerRequestId", self.request_id.map(Value::String)),
            ("error", self.error),
        ]
        .into_iter()
        .filter_map(|(key, item)| item.map(|item| (key.to_owned(), item)))
        .collect()
    }
}

fn coverage(unsent: bool, complete: bool, counters: Counters) -> Coverage {
    match terminal_attempt_coverage(unsent, complete, counters != Counters::default()) {
        AttemptCoverage::Complete => Coverage::Complete,
        AttemptCoverage::Missing => Coverage::Missing,
        AttemptCoverage::Partial => Coverage::Partial,
        AttemptCoverage::NotApplicable => Coverage::NotApplicable,
    }
}

pub fn transport_attempt(packet: &str) -> serde_json::Result<String> {
    let input: Input = serde_json::from_str(&js_json_utf16::encode(packet))?;
    let terminal = input.terminal;
    let duration_ms = (input.ended.monotonic_ms - input.started.monotonic_ms).max(0.);
    let evidence = terminal.reported.as_ref().map(validate).unwrap_or_default();
    let coverage = coverage(
        matches!(terminal.dispatch_state, DispatchState::NotSent),
        evidence.complete && terminal.usage_final != Some(false),
        evidence.counters,
    );
    let details = Details {
        origin: Some(input.origin),
        first: input.first,
        http_status: terminal.http_status,
        request_id: terminal.provider_request_id,
        error: terminal.error,
    };
    let extra = details.fields(input.started.monotonic_ms, duration_ms);
    let row = AttemptRecord {
        attempt_id: input.attempt_id,
        span_id: input.span_id,
        attempt_number: input.attempt_number,
        status: terminal.status,
        started_at: input.started.at,
        ended_at: input.ended.at,
        duration_ms,
        dispatch_state: terminal.dispatch_state,
        coverage,
        reported: projected(evidence.counters),
        extra,
    };
    Ok(js_json_utf16::decode_with(serde_json::to_string(&row)?, true))
}

impl OpenAttempt {
    /// End the attempt together with its call.
    fn close(self, record: &ModelRecord, (started_ms, ended_ms): (f64, f64), sent: bool) -> AttemptRecord {
        let duration_ms = (ended_ms - self.started.monotonic_ms).max(0.);
        let first = record.first_output_ms.map(|delay| started_ms + delay);
        let first = first.map(|first| call_first_output_ms(self.started.monotonic_ms, first, duration_ms));
        let aborted = record.status == Status::Aborted;
        let extra = [
            ("origin", Some(json!(self.origin))),
            ("firstOutputMs", first.map(|first| json!(first))),
            ("error", record.extra.get("error").cloned()),
        ];
        AttemptRecord {
            attempt_id: self.attempt_id,
            span_id: self.span_id,
            attempt_number: self.attempt_number,
            status: if aborted { Status::Aborted } else { Status::Unknown },
            started_at: self.started.at,
            ended_at: record.ended_at.clone(),
            duration_ms,
            dispatch_state: DispatchState::unfinished(sent),
            coverage: Coverage::Missing,
            reported: UsageCounters::default(),
            extra: extra
                .into_iter()
                .filter_map(|(key, item)| item.map(|item| (key.to_owned(), item)))
                .collect(),
        }
    }
}

impl Transport {
    /// Add the attempts to the record. They end with their call at the latest.
    pub(in crate::run_engine) fn apply(
        mut self,
        record: &mut ModelRecord,
        clock: (f64, f64),
        end: &crate::run_engine::ModelEnd,
    ) {
        let stuck = matches!(end.call, crate::run_engine::CallEnd::Stuck);

        for attempt in std::mem::take(&mut self.open).into_iter().flatten() {
            let mut row = attempt.close(record, clock, self.dispatched);
            if stuck {
                row.extra.retain(|key, _| key == "origin");
            }
            self.attempts.push(row);
        }
        let state = self.attempts.last().map(|row| row.dispatch_state);
        self.attempts.sort_by_key(|row| row.attempt_number);
        if let Some(delay) = record.first_output_ms {
            record.first_output_ms = Some(call_first_output_ms(0., delay, record.duration_ms));
        }
        let unsent = (!self.dispatched).then_some(DispatchState::NotSent);
        record.dispatch_state = state.or(unsent).or(record.dispatch_state);
        record.attempts = self.attempts;
        if let Some(usage) = &end.attempts {
            usage.apply(record);
        }
    }
}
