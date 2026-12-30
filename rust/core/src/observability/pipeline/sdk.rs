//! The public bus uses the same admission, eviction and receipt transitions as the binding.
use super::{Pipeline, field};
use crate::observability::{
    bus,
    delivery::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationEvent},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, DeliveryError>;
const SINK: &str = "exporter";

/// Observation payload policy. Explicit secret fields are always redacted.
#[derive(Default, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentPolicy {
    /// Exclude content by default.
    #[default]
    None,
    /// Keep only shapes and lengths for content.
    Metadata,
    /// Include content subject to the redaction rules.
    Redacted,
    /// Include full content.
    Full,
}

/// Log severity, ordered from trace through fatal.
#[derive(Default, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Finest detail.
    Trace,
    /// Diagnostic information.
    Debug,
    /// Normal operations. The default threshold.
    #[default]
    Info,
    /// Recoverable degradation.
    Warn,
    /// Operation failure.
    Error,
    /// Unrecoverable failure.
    Fatal,
}

/// Limits are validated using the same rules as createObservability.
#[derive(Default, Clone)]
#[non_exhaustive]
pub struct BusOptions {
    /// Maximum events in memory. Defaults to 10000.
    pub max_queue_events: Option<u32>,
    /// Queue byte cap. Defaults to 16 MiB.
    pub max_queue_bytes: Option<u32>,
    /// Events per delivery. Defaults to 256.
    pub max_batch_events: Option<u32>,
    /// Batch byte cap. Defaults to 512 KiB.
    pub max_batch_bytes: Option<u32>,
    /// Time budget per flush. Defaults to 10000 ms.
    pub flush_timeout_ms: Option<u32>,
    /// Time budget per shutdown. Defaults to 30000 ms.
    pub shutdown_timeout_ms: Option<u32>,
    /// Privacy filter. Defaults to none.
    pub content: ContentPolicy,
    /// First admitted log severity. Defaults to info.
    pub minimum_log_level: LogLevel,
}

fn limit(name: &str, value: Option<u32>) -> Result<u64> {
    bus::limit(&json!([name, value, value.is_none()]))
        .map_err(|e| DeliveryError::new(e.message))?
        .as_u64()
        .ok_or_else(invalid)
}
fn budget(name: &str, value: Option<u32>) -> Result<f64> {
    Ok(f64::from(u32::try_from(limit(name, value)?).map_err(|_| invalid())?))
}

fn invalid() -> DeliveryError {
    DeliveryError::new("Invalid observation packet")
}

/// Admission of an event.
#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CaptureStatus {
    /// The event was captured.
    Accepted,
    /// The event was refused.
    Rejected,
}

/// Immediate capture status. Queue acceptance does not imply durable delivery.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureReceipt {
    /// Stable event id.
    pub event_id: String,
    /// Whether the queue accepted the event.
    pub status: CaptureStatus,
    /// Reason for rejection.
    pub reason: Option<String>,
}

/// Snapshot of lifetime queue counters.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationHealth {
    /// Number of queued observations.
    pub queued_events: u64,
    /// Successful admissions.
    pub accepted: u64,
    /// Fully acknowledged observations.
    pub exported: u64,
    /// Evicted verbose events.
    pub dropped_verbose: u64,
    /// Evicted normal events.
    pub dropped_normal: u64,
    /// Critical events that could not be admitted.
    pub critical_rejected: u64,
    /// Failed or invalid delivery attempts.
    pub exporter_failures: u64,
}

/// A finite flush target. Captures after the snapshot belong to a future flush.
pub struct Targets(Value);

/// A single delivery with queue identities private to the pipeline.
pub struct Selection {
    keys: Vec<u64>,
    /// The batch to submit.
    pub batch: ObservationDeliveryBatch,
}

/// A single-sink queue with explicit bounded draining.
pub struct Queue {
    bus: Pipeline,
    minimum: LogLevel,
    /// Per-flush timeout in milliseconds.
    pub flush_ms: u64,
    /// Shutdown timeout in milliseconds.
    pub shutdown_ms: u64,
}

impl Queue {
    /// Validate options and create an empty queue.
    pub fn new(options: BusOptions) -> Result<Self> {
        let mut bus = Pipeline::new(
            budget("maxQueueEvents", options.max_queue_events)?,
            budget("maxQueueBytes", options.max_queue_bytes)?,
            budget("maxBatchEvents", options.max_batch_events)?,
            budget("maxBatchBytes", options.max_batch_bytes)?,
        )
        .map_err(|_| invalid())?;
        bus.content = json!(options.content).as_str().ok_or_else(invalid)?.to_owned();
        Ok(Self {
            bus,
            minimum: options.minimum_log_level,
            flush_ms: limit("flushTimeoutMs", options.flush_timeout_ms)?,
            shutdown_ms: limit("shutdownTimeoutMs", options.shutdown_timeout_ms)?,
        })
    }

    fn command(&mut self, name: &str, input: Value) -> Result<Value> {
        self.bus.command(name, input).map_err(|e| DeliveryError::new(e.message))
    }

    /// Apply privacy policy and queue admission.
    pub fn capture(&mut self, event: &ObservationEvent) -> Result<CaptureReceipt> {
        let reply = self
            .bus
            .capture(&serde_json::to_value(event)?, json!([SINK]))
            .map_err(|e| DeliveryError::new(e.message))?;
        let receipt = reply
            .get("receipt")
            .ok_or_else(|| DeliveryError::new("Invalid observation event"))?;
        Ok(serde_json::from_value(receipt.clone())?)
    }

    /// Sample identifiers and time only for admitted log levels.
    pub fn log(
        &mut self,
        level: LogLevel,
        message: &str,
        facts: impl FnOnce() -> Result<LogPoint>,
    ) -> Result<Option<CaptureReceipt>> {
        let priority = crate::observability::logger_priority(&json!([level, self.minimum]));
        if priority.is_null() {
            return Ok(None);
        }
        let p = facts()?;
        let data = json!({"level":level,"message":message,"fields":p.fields});
        let position = [
            json!(p.id),
            json!(p.sequence),
            json!(p.moment.at),
            json!(p.moment.elapsed_ms),
        ];
        let mut event = crate::observability::logger::envelope(data, priority, position);
        if let Some(record) = event.as_object_mut() {
            record.insert(
                "correlation".into(),
                json!({"traceId":p.trace_id,"spanId":p.span_id,
                "runId":"logger","parentSpanId":null}),
            );
            record.insert(
                "resource".into(),
                json!({"sdkName":"ai-agent-sdk",
                "sdkVersion":env!("CARGO_PKG_VERSION"),"runtime":"unknown"}),
            );
        }
        self.capture(&serde_json::from_value(event)?).map(Some)
    }

    /// Current occupancy and counters.
    pub fn health(&mut self) -> Result<ObservationHealth> {
        Ok(serde_json::from_value(self.command("health", Value::Null)?)?)
    }

    /// Stop admission and return a snapshot for shutdown, or snapshot a regular flush.
    pub fn targets(&mut self, closing: bool) -> Result<Targets> {
        Ok(Targets(
            self.command(if closing { "closing" } else { "ids" }, Value::Null)?,
        ))
    }

    /// Select the next bounded batch in insertion order.
    pub fn select(&mut self, targets: &Targets, id: String) -> Result<Option<Selection>> {
        let keys: Vec<u64> = serde_json::from_value(self.command("select", json!([targets.0, SINK]))?)?;
        if keys.is_empty() {
            return Ok(None);
        }
        let records = self.command("batch", json!({"keys":keys,"id":id}))?;
        let events = serde_json::from_value(field(&records, "events").clone())?;
        Ok(Some(Selection {
            keys,
            batch: ObservationDeliveryBatch::new(id, events),
        }))
    }

    /// Retire only acknowledged event identities. Reject foreign or repeated identities.
    pub fn settle(&mut self, selection: Selection, reply: Option<ExportAck>, at: String) -> Result<bool> {
        let Some(reply) = reply.filter(|r| valid_ack(&selection.batch, r)) else {
            self.bus.increment("exporterFailures").map_err(|_| invalid())?;
            return Ok(false);
        };
        let accepted = reply.accepted_event_ids;
        let keys: Vec<_> = selection
            .keys
            .iter()
            .zip(&selection.batch.events)
            .filter_map(|(key, event)| accepted.contains(&event.event_id).then_some(key))
            .collect();
        self.command("ack", json!({"keys":keys,"id":SINK,"at":at}))?;
        Ok(keys.len() == selection.keys.len())
    }

    /// Finish shutdown and stop retaining queued payloads.
    pub fn close(&mut self) -> Result<()> {
        self.command("closed", Value::Null)?;
        Ok(())
    }
}

fn valid_ack(batch: &ObservationDeliveryBatch, ack: &ExportAck) -> bool {
    if ack.batch_id != batch.id || !ack.accepted_run_ids.is_empty() {
        return false;
    }
    let allowed = ids(batch.events.iter().map(|event| &event.event_id));
    let proposed = ids(ack.accepted_event_ids.iter());
    allowed
        .zip(proposed)
        .is_some_and(|(a, b)| crate::delivery::delivery_ack_ids(&a, &b))
}

fn ids<'a>(items: impl Iterator<Item = &'a String>) -> Option<Vec<u16>> {
    let mut words = Vec::new();
    for id in items {
        words.push(u16::try_from(id.encode_utf16().count()).ok()?);
        words.extend(id.encode_utf16());
    }
    Some(words)
}

/// Host-supplied time and identities of a log point.
pub struct LogPoint {
    /// Event id.
    pub id: String,
    /// Sequence within the logger.
    pub sequence: u64,
    /// Correlation trace.
    pub trace_id: String,
    /// Correlation span.
    pub span_id: String,
    /// Host wall and monotonic time.
    pub moment: crate::run_engine::agent::Moment,
    /// Scoped log data.
    pub fields: serde_json::Map<String, Value>,
}
