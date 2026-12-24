//! Inactive-exporter HTTP accounting. The adapter owns dispatch and retries.
//! A physical attempt ends synchronously, then the model step merges all rows.
use super::{AttemptRecord, Coverage, DispatchState, ModelRecord, Status};
use crate::{
    accounting::{UsageCounters as Counters, sum_usage_counters},
    attempts::{AttemptCoverage, terminal_attempt_coverage},
    js_json_utf16,
    model::UsageCounters,
    run_engine::usage::{projected, validate},
    runtime::policy::call_first_output_ms,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Transport {
    pub(in crate::run_engine) attempts: Vec<AttemptRecord>,
    /// One place per attempt, empty once the adapter has ended it.
    #[serde(default)]
    open: Vec<Option<OpenAttempt>>,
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

pub fn transport_attempt(packet: &str) -> serde_json::Result<String> {
    let input: Input = serde_json::from_str(&js_json_utf16::encode(packet))?;
    let terminal = input.terminal;
    let duration_ms = (input.ended.monotonic_ms - input.started.monotonic_ms).max(0.);
    let evidence = terminal.reported.as_ref().map(validate).unwrap_or_default();
    let coverage = match terminal_attempt_coverage(
        matches!(terminal.dispatch_state, DispatchState::NotSent),
        evidence.complete && terminal.usage_final != Some(false),
        evidence.counters != Counters::default(),
    ) {
        AttemptCoverage::Complete => Coverage::Complete,
        AttemptCoverage::Missing => Coverage::Missing,
        AttemptCoverage::Partial => Coverage::Partial,
        AttemptCoverage::NotApplicable => Coverage::NotApplicable,
    };
    let extra = [
        ("origin", Some(json!(input.origin))),
        (
            "firstOutputMs",
            input
                .first
                .map(|first| json!(call_first_output_ms(input.started.monotonic_ms, first, duration_ms))),
        ),
        ("httpStatus", terminal.http_status.map(Value::from)),
        ("providerRequestId", terminal.provider_request_id.map(Value::String)),
        ("error", terminal.error),
    ]
    .into_iter()
    .filter_map(|(key, item)| item.map(|item| (key.to_owned(), item)))
    .collect();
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
            dispatch_state: if sent {
                DispatchState::Unknown
            } else {
                DispatchState::NotSent
            },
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
    pub(in crate::run_engine) fn apply(mut self, record: &mut ModelRecord, clock: (f64, f64), stuck: bool) {
        let mut tally = self.tally();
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
        let totals = tally.settle(Some(&record.reported));
        for row in &mut self.attempts {
            if let Some(own) = tally.credited(row.attempt_number) {
                row.reported = projected(own.counters);
                row.coverage = own.coverage;
            }
        }
        let unsent = (!self.dispatched).then_some(DispatchState::NotSent);
        record.dispatch_state = state.or(unsent).or(record.dispatch_state);
        record.attempts = self.attempts;
        if let Some(totals) = totals {
            record.possibly_billed_attempts_without_usage = totals.missing;
            record.reported = totals.reported;
            record.coverage = totals.coverage;
            record.authoritative = totals.exact && !stuck;
        }
    }

    pub(in crate::run_engine) fn tally(&self) -> Tally {
        let ended = self.attempts.iter().map(|row| Row {
            number: row.attempt_number,
            counters: validate(&row.reported).counters,
            coverage: row.coverage,
        });
        let mut open = self.open.iter().flatten().map(|row| row.attempt_number);
        let credited = match (open.next(), open.next()) {
            (None, _) => self.attempts.iter().map(|row| row.attempt_number).max(),
            (only, None) => only,
            _ => None,
        };
        let open = self.open.iter().flatten().map(|row| Row {
            number: row.attempt_number,
            counters: Counters::default(),
            coverage: Coverage::Missing,
        });
        let rows: Vec<_> = ended.chain(open).collect();
        Tally {
            recorded: !rows.is_empty() || self.declared || !self.dispatched,
            rows,
            credited,
        }
    }
}

struct Row {
    number: u32,
    counters: Counters,
    coverage: Coverage,
}

/// The usage that the attempts of one call add up to.
pub(in crate::run_engine) struct Tally {
    rows: Vec<Row>,
    recorded: bool,
    /// The attempt that the usage in the stream belongs to: the open one, or
    /// the last one. Two open attempts leave no answer.
    credited: Option<u32>,
}

pub(in crate::run_engine) struct Totals {
    pub(in crate::run_engine) reported: UsageCounters,
    pub(in crate::run_engine) exact: bool,
    coverage: Coverage,
    missing: u64,
}

impl Tally {
    fn credited(&self, number: u32) -> Option<&Row> {
        self.rows
            .iter()
            .find(|row| row.number == number && self.credited == Some(number))
    }

    /// The totals, unless the adapter keeps no record of its attempts. The
    /// counters that an attempt reports itself come before those in the stream.
    pub(in crate::run_engine) fn settle(&mut self, usage: Option<&UsageCounters>) -> Option<Totals> {
        if !self.recorded {
            return None;
        }
        let stream = usage.map(validate).unwrap_or_default().counters;
        let credited = self.credited;
        if let Some(row) = self.rows.iter_mut().find(|row| credited == Some(row.number))
            && stream != Counters::default()
        {
            row.counters = row.counters.completed_by(stream);
            if row.coverage == Coverage::Missing {
                row.coverage = Coverage::Partial;
            }
        }
        Some(self.totals(stream))
    }

    fn totals(&self, stream: Counters) -> Totals {
        let all = |test: fn(Coverage) -> bool| self.rows.iter().all(|row| test(row.coverage));
        let missing = self.rows.iter().filter(|row| row.coverage == Coverage::Missing).count();
        let missing = u64::try_from(missing).unwrap_or(u64::MAX);
        let Ok(total) = sum_usage_counters(self.rows.iter().map(|row| row.counters)) else {
            return Totals {
                reported: projected(stream),
                coverage: Coverage::Partial,
                missing,
                exact: false,
            };
        };
        let merged = total.counters.lower_bound(stream);
        let coverage = if all(|coverage| coverage == Coverage::NotApplicable) {
            Coverage::NotApplicable
        } else if all(|coverage| matches!(coverage, Coverage::Missing | Coverage::NotApplicable)) {
            Coverage::Missing
        } else if merged == total.counters
            && all(|coverage| matches!(coverage, Coverage::Complete | Coverage::NotApplicable))
        {
            Coverage::Complete
        } else {
            Coverage::Partial
        };
        Totals {
            reported: projected(merged),
            exact: !total.overflow && matches!(coverage, Coverage::Complete | Coverage::NotApplicable),
            coverage,
            missing,
        }
    }
}
