//! Public, privacy-filtered event envelopes. The wire data is shared with local diagnostics.
use super::local;
use crate::run_engine::agent::{Moment, Report};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Position in a span.
#[derive(Debug, Deserialize, Clone, Copy, Eq, PartialEq)]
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
#[derive(Debug, Deserialize)]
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
#[derive(Debug, Deserialize)]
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
    pub monotonic_ms: f64,
    /// Delivery priority.
    pub priority: String,
    /// SDK and application metadata.
    pub resource: Map<String, Value>,
    /// Span and run identity.
    pub correlation: Correlation,
    /// Sanitized fields specific to the operation.
    pub data: Map<String, Value>,
}

/// Terminal status of an observed run.
#[derive(Clone, Copy)]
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

/// Complete a run span from the session's single terminal report. The host supplies
/// the start and end samples, span identity and two independent delivery IDs.
pub fn run_observations(
    report: &Report,
    status: RunStatus,
    [start, end]: [&Moment; 2],
    [span, opened, closed]: [String; 3],
) -> Option<[ObservationEvent; 2]> {
    let resource = json!({"sdkName":"ai-agent-sdk","sdkVersion":env!("CARGO_PKG_VERSION"),"runtime":"unknown"});
    let correlation = json!({
        "traceId":report.trace_id, "spanId":span, "parentSpanId":null, "runId":report.run_id
    });
    let prepare = |id: String, sequence: u32, phase: &str, sample: &Moment, data: Value| {
        let event = local::project(json!([
            id,
            sequence,
            "sdk.agent.run",
            phase,
            sample.at,
            sample.elapsed_ms,
            resource,
            correlation,
            data
        ]))?;
        let (prepared, _) = local::prepare(&event, "metadata", &resource)?;
        serde_json::from_value(prepared).ok()
    };
    let summary = json!({
        "completed":matches!(status, RunStatus::Success),
        "status":status.label(),
        "durationMs":report.duration_ms,
        "usage":report.usage,
        "authoritative":report.authoritative,
        "operationCounts":{"modelCalls":report.model_calls,"toolCalls":report.tool_calls},
    });
    Some([
        prepare(opened, 1, "start", start, json!({}))?,
        prepare(closed, 2, "end", end, summary)?,
    ])
}
