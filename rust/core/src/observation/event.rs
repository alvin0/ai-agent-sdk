//! Public, privacy-filtered event envelopes. The wire data is shared with local diagnostics.
mod calls;
use super::local;
use crate::run_engine::agent::{Moment, Report};
pub use calls::{CallIds, CallKind, CallSpan, CallSpans};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Position in a span.
#[derive(Debug, Deserialize, Serialize, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ObservationPhase {
    /// Initial observation.
    Start,
    /// Terminal observation.
    End,
    /// A standalone measurement.
    Point,
}

/// Identities associated with a sanitized observation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Correlation {
    /// Trace shared with the report.
    pub trace_id: String,
    /// Unique span within this trace.
    pub span_id: String,
    /// Caller span, if present.
    pub parent_span_id: Option<String>,
    /// Operation that produced the observation.
    pub run_id: String,
}

/// The event shared with the local diagnostic queue after privacy and size checks.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationEvent {
    /// Delivery schema.
    pub schema_version: u32,
    /// Unique identifier for deduplication.
    pub event_id: String,
    /// One-based position within the run.
    pub sequence: u64,
    /// SDK operation, for example sdk.agent.run.
    pub name: String,
    /// Position within the span.
    pub phase: ObservationPhase,
    /// UTC wall time.
    pub occurred_at: String,
    /// Elapsed time from the host's monotonic origin.
    #[serde(serialize_with = "crate::observability::delivery::milliseconds")]
    pub monotonic_ms: f64,
    /// Delivery priority.
    pub priority: String,
    /// SDK and application metadata.
    pub resource: Map<String, Value>,
    /// Span and run identity.
    pub correlation: Correlation,
    /// Sanitized fields specific to the operation.
    pub data: Map<String, Value>,
    /// Child call details, if call spans were requested.
    #[serde(skip)]
    pub call: Option<CallSpan>,
}

/// Terminal status of an observed run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunStatus {
    /// The run produced an answer.
    Success,
    /// The run failed.
    Error,
    /// The run was cancelled or dropped.
    Aborted,
}

impl RunStatus {
    const fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::Aborted => "aborted",
        }
    }
}

/// Token evidence already reported by the embedding driver.
#[derive(Default)]
pub struct EmbeddingSummary {
    /// Input tokens reported for the call, if known.
    pub input_tokens: Option<u64>,
    /// Total tokens reported for the call, if known.
    pub total_tokens: Option<u64>,
    /// Batch attempts including retries.
    pub provider_attempts: u32,
    /// Number of completed batches.
    pub batches: u32,
}

/// Identity of a span retained between its independent start and terminal observations.
pub struct RuntimeSpan {
    name: &'static str,
    correlation: Value,
    started: f64,
}

impl RuntimeSpan {
    /// Use the same IDs as the session, including the caller-supplied trace.
    pub fn run(input: &crate::run_engine::agent::RunInput) -> Self {
        Self {
            name: "sdk.agent.run",
            correlation: json!({
                "traceId":input.trace_id, "spanId":input.span_id, "parentSpanId":null, "runId":input.run_id
            }),
            started: input.started.elapsed_ms,
        }
    }

    /// Open one logical embedding operation, independent of physical batch attempts.
    pub fn embedding([run, trace, span]: [String; 3], sample: &Moment) -> Self {
        Self {
            name: "sdk.embedding.call",
            correlation: json!({"traceId":trace,"spanId":span,"parentSpanId":null,"runId":run}),
            started: sample.elapsed_ms,
        }
    }

    /// Produce the first event before starting work.
    pub fn start(&self, id: String, sample: &Moment) -> Option<ObservationEvent> {
        self.prepare(id, sample, None)
    }

    /// Build the terminal event from the final report, if one was produced.
    pub fn finish_run(
        self,
        id: String,
        sample: &Moment,
        outcome: (RunStatus, Option<&Report>),
    ) -> Option<ObservationEvent> {
        let (status, report) = outcome;
        let mut data = self.terminal(status, sample);
        if let Some(report) = report {
            data.insert("durationMs".into(), json!(report.duration_ms));
            data.insert("usage".into(), json!(report.usage));
            data.insert("authoritative".into(), json!(report.authoritative));
            let counts = json!({"modelCalls":report.model_calls,"toolCalls":report.tool_calls});
            data.insert("operationCounts".into(), counts);
        }
        self.prepare(id, sample, Some(data))
    }

    /// Summarize an embedding. No input text, provider payload or vector is retained.
    pub fn finish_embedding(
        self,
        id: String,
        sample: &Moment,
        outcome: (RunStatus, Option<EmbeddingSummary>),
    ) -> Option<ObservationEvent> {
        let (status, report) = outcome;
        let mut data = self.terminal(status, sample);
        if let Some(usage) = report {
            data.insert("providerAttempts".into(), json!(usage.provider_attempts));
            data.insert("batchCount".into(), json!(usage.batches));
            data.insert(
                "usage".into(),
                json!({"inputTokens":usage.input_tokens,"totalTokens":usage.total_tokens}),
            );
        }
        self.prepare(id, sample, Some(data))
    }

    fn terminal(&self, status: RunStatus, sample: &Moment) -> Map<String, Value> {
        Map::from_iter([
            ("completed".into(), json!(matches!(status, RunStatus::Success))),
            ("status".into(), json!(status.label())),
            ("durationMs".into(), json!((sample.elapsed_ms - self.started).max(0.0))),
        ])
    }

    fn prepare(&self, id: String, sample: &Moment, data: Option<Map<String, Value>>) -> Option<ObservationEvent> {
        let resource = json!({"sdkName":"ai-agent-sdk","sdkVersion":env!("CARGO_PKG_VERSION"),"runtime":"unknown"});
        let (sequence, phase) = if data.is_some() { (2, "end") } else { (1, "start") };
        let event = local::project(json!([
            id,
            sequence,
            self.name,
            phase,
            sample.at,
            sample.elapsed_ms,
            resource,
            self.correlation,
            data.unwrap_or_default()
        ]))?;
        let (prepared, _) = local::prepare(&event, "metadata", &resource)?;
        serde_json::from_value(prepared).ok()
    }
}
