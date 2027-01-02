//! The HTTP decoder publishes cumulative usage here before yielding a chunk.
//! Dropping a reader or expiring its timer can therefore still settle its bill.
use super::{AttemptRecord, Coverage, Details, DispatchState, ModelRecord, Status, Transport, projected};
use crate::{
    accounting::UsageValidation,
    run_engine::{
        agent::{Clock, ModelRequest, Moment, Usage},
        session::Stamp,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// A terminal record never carries the provider's original message or credentials.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ReportError {
    /// The sanitized error type, normally `Error`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Public description, independent of the provider's response body.
    pub message: String,
    /// Stable failure code, defaulting to `OPERATION_FAILED`.
    pub code: String,
    /// HTTP status if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Adapter retry hint, absent if the adapter provided no hint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

/// The billed evidence for one physical provider attempt, in call and dispatch order.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AttemptUsage {
    /// Identity of the logical model invocation.
    #[serde(skip)]
    pub model_call_id: String,
    /// Identity of the individual send.
    pub attempt_id: String,
    /// Trace span of the individual send.
    pub span_id: String,
    /// Whether the attempt succeeded, failed, or was interrupted.
    pub status: Status,
    /// Wall clock time when this attempt started.
    pub started_at: String,
    /// Terminal time, defaulting to call end for unfinished attempts.
    pub ended_at: String,
    /// Elapsed time on the monotonic clock.
    pub duration_ms: f64,
    /// Time until the first output, absent if none was observed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_output_ms: Option<f64>,
    /// HTTP origin without path, query or credentials, absent for local models.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Status from the HTTP response, absent before headers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    /// Request identifier, if supplied by the provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
    /// Public diagnostic, absent without a reported failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ReportError>,
    /// Estimate if supplied, separate from provider counters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated: Option<Usage>,
    /// One-based index within that invocation.
    #[serde(rename = "attemptNumber")]
    pub number: u32,
    /// Whether this send reached the provider. Unknown sends can incur charges.
    pub dispatch_state: DispatchState,
    /// The last counters reported for this attempt.
    #[serde(rename = "reported")]
    pub usage: Usage,
    /// Whether the attempt provided a complete final usage report.
    pub coverage: Coverage,
}

impl ModelRecord {
    pub(in crate::run_engine) fn bills(&self) -> impl Iterator<Item = AttemptUsage> {
        self.attempts.iter().map(|row| AttemptUsage {
            model_call_id: self.model_call_id.clone(),
            attempt_id: row.attempt_id.clone(),
            span_id: row.span_id.clone(),
            status: row.status,
            started_at: row.started_at.clone(),
            ended_at: row.ended_at.clone(),
            duration_ms: row.duration_ms,
            first_output_ms: row.extra.get("firstOutputMs").and_then(Value::as_f64),
            origin: row.extra.get("origin").and_then(Value::as_str).map(str::to_owned),
            http_status: row
                .extra
                .get("httpStatus")
                .and_then(|v| u16::try_from(v.as_u64()?).ok()),
            provider_request_id: row
                .extra
                .get("providerRequestId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            error: row.extra.get("error").and_then(|v| ReportError::deserialize(v).ok()),
            estimated: row
                .extra
                .get("estimated")
                .map(|v| Usage::from(&projected(crate::accounting::usage::read_counters(v)))),
            number: row.attempt_number,
            dispatch_state: row.dispatch_state,
            usage: Usage::from(&row.reported),
            coverage: row.coverage,
        })
    }
}

struct Attempt {
    details: Details,
    dispatch: DispatchState,
    from_stream: bool,
    started: Moment,
    ended: Option<Moment>,
    usage: UsageValidation,
    final_usage: bool,
    status: Status,
}

struct Tracker {
    clock: Arc<dyn Clock>,
    rows: Mutex<Vec<Attempt>>,
}

/// A request and its completion share this handle, including across provider retries.
#[derive(Clone, Default)]
pub struct AttemptLog(Option<Arc<Tracker>>);

impl ModelRequest {
    /// Supply one physical bill from a custom adapter, in request order, before the stream ends.
    /// Call once per attempt, including failed sends. An unfinished attempt uses [Status::Unknown].
    /// Without an attempt log the call has no effect. Adapters without retries can just stream usage.
    pub fn record_provider_attempt(&self, status: Status, dispatch: DispatchState, reported: Usage) {
        let Some(log) = &self.attempts.0 else { return };
        let started = log.clock.now();
        let usage = crate::run_engine::usage::provider(&reported.into());
        log.push(Attempt {
            ended: (status != Status::Unknown).then(|| started.clone()),
            started,
            usage,
            dispatch,
            status,
            final_usage: status == Status::Success,
            from_stream: false,
            details: Details::default(),
        });
    }

    /// Attach physical attempt reporting before handing this request to a provider.
    pub fn track_attempts(&mut self, clock: Arc<dyn Clock>) -> AttemptLog {
        self.attempts = AttemptLog(Some(Arc::new(Tracker {
            clock,
            rows: Mutex::default(),
        })));
        self.attempts.clone()
    }
}

impl Tracker {
    fn push(&self, attempt: Attempt) {
        let mut rows = self.rows.lock().unwrap_or_else(|error| error.into_inner());
        if rows.last().is_some_and(|row| row.from_stream) {
            rows.pop();
        }
        rows.push(attempt);
    }
}

impl AttemptLog {
    // A fallback provider can be a plain Rust model, with no HTTP attempt of its own.
    // Keep its usage separate from a preceding provider that failed after progress.
    pub(crate) fn select_route(&self) {
        let Some(log) = &self.0 else { return };
        let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(previous) = rows.last_mut() {
            previous.status = Status::Error;
            let start = previous.ended.clone().unwrap_or_else(|| previous.started.clone());
            rows.push(Attempt::stream(start));
        }
    }

    pub(in crate::run_engine) fn stream(&self, usage: Usage, progress: bool, started: &Moment) {
        let Some(log) = &self.0 else { return };
        let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
        if rows.is_empty() && progress {
            rows.push(Attempt::stream(started.clone()));
        }
        // The decoder may have already seen a newer chunk than this consumer.
        if let Some(last) = rows.last_mut().filter(|row| row.from_stream) {
            last.usage = crate::run_engine::usage::provider(&usage.into());
            last.final_usage = !progress;
            if !progress {
                last.status = Status::Success;
            }
        }
    }

    pub(crate) fn begin(&self, origin: &str) {
        if let Some(log) = &self.0 {
            let started = log.clock.now();
            log.push(Attempt {
                details: Details {
                    origin: Some(origin.to_owned()),
                    ..Details::default()
                },
                dispatch: DispatchState::Unknown,
                from_stream: false,
                started,
                ended: None,
                usage: UsageValidation::default(),
                final_usage: false,
                status: Status::Unknown,
            });
        }
    }

    pub(crate) fn observe(&self, usage: UsageValidation, progress: bool) {
        if let Some(log) = &self.0 {
            let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(last) = rows.last_mut() {
                last.usage = usage;
                last.final_usage = !progress;
            }
        }
    }

    pub(crate) fn headers(&self, status: Option<u16>, request_id: Option<&str>) {
        let Some(log) = &self.0 else { return };
        let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(last) = rows.last_mut() {
            last.dispatch = DispatchState::Sent;
            last.details.http_status = status;
            last.details.request_id = request_id.map(str::to_owned);
        }
    }

    pub(in crate::run_engine) fn output(&self, now: f64) {
        let Some(log) = &self.0 else { return };
        let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(last) = rows.last_mut() {
            last.details.first.get_or_insert(now);
        }
    }

    pub(crate) fn finish(&self, status: Status, error: Option<Value>) {
        let Some(log) = &self.0 else { return };
        let ended = log.clock.now();
        let mut rows = log.rows.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(last) = rows.last_mut() {
            last.status = status;
            last.details.error = error;
            last.ended = Some(ended);
        }
    }

    pub(in crate::run_engine) fn transport(&self, id: &str, end: &Stamp) -> Option<Transport> {
        let log = self.0.as_ref()?;
        let rows = std::mem::take(&mut *log.rows.lock().unwrap_or_else(|error| error.into_inner()));
        if rows.is_empty() {
            return None;
        }
        let attempts = rows
            .into_iter()
            .zip(1..)
            .map(|(row, n)| row.record(n, id, end))
            .collect::<Vec<_>>();
        Some(Transport {
            open: attempts.iter().map(|_| None).collect(),
            attempts,
            usage_at: Vec::new(),
            declared: true,
            dispatched: true,
            retry: Default::default(),
        })
    }
}

impl Attempt {
    fn stream(started: Moment) -> Self {
        Self {
            details: Details::default(),
            from_stream: true,
            dispatch: DispatchState::Sent,
            started,
            ended: None,
            usage: UsageValidation::default(),
            final_usage: false,
            status: Status::Unknown,
        }
    }

    fn record(self, number: u32, id: &str, end: &Stamp) -> AttemptRecord {
        let ended = self.ended.map(Stamp::from);
        let ended = ended.as_ref().unwrap_or(end);
        let complete = self.final_usage && self.usage.complete && self.status == Status::Success;
        let duration_ms = (ended.monotonic_ms - self.started.elapsed_ms).max(0.);
        AttemptRecord {
            attempt_id: format!("{id}-{number}"),
            span_id: format!("{id}-{number}"),
            attempt_number: number,
            status: self.status,
            started_at: self.started.at,
            ended_at: ended.at.clone(),
            duration_ms,
            dispatch_state: self.dispatch,
            coverage: super::coverage(self.dispatch == DispatchState::NotSent, complete, self.usage.counters),
            reported: projected(self.usage.counters),
            extra: self.details.fields(self.started.elapsed_ms, duration_ms),
        }
    }
}
