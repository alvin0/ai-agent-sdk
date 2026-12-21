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
    dispatched: bool,
    retry: Retry,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Retry {
    Normal { retryable_codes: Vec<String> },
    Always,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moment {
    at: String,
    monotonic_ms: f64,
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

impl Transport {
    pub(in crate::run_engine) fn apply(
        self,
        record: &mut ModelRecord,
        failure: Option<&crate::run_engine::ModelFailure>,
    ) {
        if let Some(failure) = failure {
            let retryable = match &self.retry {
                Retry::Normal { retryable_codes } => retryable_codes.contains(&failure.code),
                Retry::Always => true,
            };
            let mut error = failure.span_error();
            if let Some(fields) = error.as_object_mut() {
                fields.insert("retryable".into(), Value::Bool(retryable));
            }
            record.extra.insert("error".into(), error);
        }
        if let Some(delay) = record.first_output_ms {
            record.first_output_ms = Some(call_first_output_ms(0., delay, record.duration_ms));
        }
        self.rollup(record);
        if failure.is_none() {
            record.extra.remove("error");
            if record.coverage == Coverage::Missing {
                record.extra.insert(
                    "error".into(),
                    json!({
                        "type":"UsageMissingError","code":"USAGE_MISSING",
                        "message":"model call may have been dispatched but no provider usage was reported"
                    }),
                );
            }
        }
    }

    fn rollup(self, record: &mut ModelRecord) {
        record.attempts = self.attempts;
        if record.attempts.is_empty() {
            if !self.dispatched {
                record.dispatch_state = Some(DispatchState::NotSent);
                record.coverage = Coverage::NotApplicable;
                record.possibly_billed_attempts_without_usage = 0;
            }
            return;
        }
        record.dispatch_state = record.attempts.last().map(|row| row.dispatch_state);
        let mut missing = 0;
        let mut applicable = false;
        let mut complete = true;
        for row in &record.attempts {
            applicable |= row.coverage != Coverage::NotApplicable;
            complete &= matches!(row.coverage, Coverage::Complete | Coverage::NotApplicable);
            missing += u64::from(row.coverage == Coverage::Missing);
        }
        record.possibly_billed_attempts_without_usage = missing;
        let Ok(total) = sum_usage_counters(record.attempts.iter().map(|r| validate(&r.reported).counters)) else {
            record.coverage = Coverage::Partial;
            record.authoritative = false;
            return;
        };
        let merged = total.counters.lower_bound(validate(&record.reported).counters);
        complete &= !total.overflow && merged == total.counters;
        record.reported = projected(merged);
        record.coverage = if !applicable {
            Coverage::NotApplicable
        } else if complete {
            Coverage::Complete
        } else if merged == Counters::default() {
            Coverage::Missing
        } else {
            Coverage::Partial
        };
        record.authoritative = complete;
    }
}
