//! Runtime delivery envelopes for durable and remote observation sinks.
pub use crate::observation::{Correlation, ObservationEvent, ObservationPhase};
use crate::{io::HostError, run_engine::agent::Usage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;

/// Failure to admit, persist or deliver a batch.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DeliveryError {
    /// Public diagnostic without endpoint credentials.
    pub message: String,
    /// Failure code when available.
    pub code: Option<String>,
    /// The transport considers another attempt possible.
    pub retryable: bool,
}
impl DeliveryError {
    /// Create a local, non-retryable error.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
            retryable: false,
        }
    }
}
impl fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DeliveryError {}
impl From<serde_json::Error> for DeliveryError {
    fn from(e: serde_json::Error) -> Self {
        Self::new(e.to_string())
    }
}
impl From<HostError> for DeliveryError {
    fn from(error: HostError) -> Self {
        if let HostError::Callback(value) = &error {
            let mut failure = Self::new(
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Observation callback failed"),
            );
            failure.code = value.get("code").and_then(Value::as_str).map(str::to_owned);
            return failure;
        }
        Self::new(error.to_string())
    }
}

fn usage<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Usage, D::Error> {
    Ok(Usage::from(&crate::model::UsageCounters::deserialize(d)?))
}

/// Coverage and token usage at run termination.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RunUsageReport {
    /// Provider-reported counters.
    #[serde(deserialize_with = "usage")]
    pub reported: Usage,
    /// Coverage counts per category.
    pub coverage: Map<String, Value>,
    /// Whether all calls have complete usage.
    pub authoritative: bool,
    /// Estimates and optional accounting evidence.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An operation split by outcome.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default)]
pub struct OperationCounts {
    /// Count across outcomes.
    pub total: u64,
    /// Successful operations.
    pub success: u64,
    /// Failed operations.
    pub error: u64,
    /// Aborted operations.
    pub aborted: u64,
    /// Rejected operations.
    pub rejected: u64,
    /// Operations without a known outcome.
    pub unknown: u64,
}

/// Final accounting delivered separately from trace events.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "run-terminal-record", rename_all = "camelCase")]
#[non_exhaustive]
pub struct RunTerminalRecord {
    /// Stable run identity.
    pub run_id: String,
    /// Trace shared by run events.
    pub trace_id: String,
    /// UTC start instant.
    pub started_at: String,
    /// UTC end instant.
    pub ended_at: String,
    /// Elapsed time in milliseconds.
    #[serde(serialize_with = "milliseconds")]
    pub duration_ms: f64,
    /// Terminal outcome.
    pub status: String,
    /// Token accounting.
    pub usage: RunUsageReport,
    /// Provider-specific call reports.
    pub model_calls: Vec<Map<String, Value>>,
    /// Snapshot references for tool sources.
    pub tool_source_snapshots: Vec<Map<String, Value>>,
    /// Counts by operation name.
    pub operation_counts: std::collections::BTreeMap<String, OperationCounts>,
    /// Support-safe diagnostics.
    pub errors: Vec<Map<String, Value>>,
}

pub(crate) fn milliseconds<S: serde::Serializer>(ms: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if let Ok(integer) = ms.to_string().parse::<i64>() {
        return serializer.serialize_i64(integer);
    }
    serializer.serialize_f64(*ms)
}

/// A delivery unit. The idempotency key identifies the complete ordered payload.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationDeliveryBatch {
    /// Stable batch identity. Reuse only for identical retries.
    pub id: String,
    /// SDK and application identity.
    pub resource: Map<String, Value>,
    /// Captured and sanitized events, in publication order.
    pub events: Vec<ObservationEvent>,
    /// Run-level receipts, in publication order.
    pub run_records: Vec<RunTerminalRecord>,
}

impl ObservationDeliveryBatch {
    /// Build an event-only batch using the first event's resource, or empty metadata.
    pub fn new(id: impl Into<String>, events: Vec<ObservationEvent>) -> Self {
        let resource = events.first().map(|e| e.resource.clone()).unwrap_or_default();
        Self {
            id: id.into(),
            resource,
            events,
            run_records: Vec::new(),
        }
    }

    /// Accept all event and run identities after successful delivery.
    pub fn acknowledge(&self) -> ExportAck {
        ExportAck {
            batch_id: self.id.clone(),
            accepted_event_ids: self.events.iter().map(|e| e.event_id.clone()).collect(),
            accepted_run_ids: self.run_records.iter().map(|r| r.run_id.clone()).collect(),
        }
    }
}

/// Explicitly accepted identities, which may be a subset of the batch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportAck {
    /// Original delivery id.
    pub batch_id: String,
    /// Accepted event ids.
    pub accepted_event_ids: Vec<String>,
    /// Accepted run ids.
    pub accepted_run_ids: Vec<String>,
}

/// Strongest storage guarantee reached by an acknowledged export.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservationBoundary {
    /// No durability promise, the default.
    #[default]
    None,
    /// Locally persisted across restarts.
    LocalDurable,
    /// Confirmed by a remote sink.
    RemoteAcknowledged,
}

/// A runtime sink. Flush and shutdown are no-ops by default.
pub trait ObservationExporter: Send + Sync + 'static {
    /// Memory-only by default. Opt into a boundary only when it is guaranteed.
    fn supports_boundary(&self, boundary: ObservationBoundary) -> bool {
        boundary == ObservationBoundary::None
    }
    /// Accept one batch or return an error.
    fn export(&self, batch: &ObservationDeliveryBatch)
    -> impl Future<Output = Result<ExportAck, DeliveryError>> + Send;
    /// Wait for outstanding writes.
    fn flush(&self) -> impl Future<Output = Result<(), DeliveryError>> + Send {
        std::future::ready(Ok(()))
    }
    /// Close and release owned resources.
    fn shutdown(&self) -> impl Future<Output = Result<(), DeliveryError>> + Send {
        std::future::ready(Ok(()))
    }
}
