//! Observation exporters and durable recovery. No sink is active by default.
mod bus;
pub use crate::core::observability::companion::trace::{
    OpenSpan, OpenTelemetryBridge, SpanContext, SpanKind, SpanStart, SpanStatus, Tracer,
};
pub use bus::{
    BusOptions, CaptureReceipt, CaptureStatus, ContentPolicy, DeliveryMode, ExportRequirement, FlushResult, LogLevel,
    Logger, MemoryObservationExporter, ObservationBus, ObservationExporterRegistration, ObservationHealth,
};
mod fetch;
mod journal;
pub use crate::core::observability::delivery::*;
pub use crate::core::observability::pipeline::sdk::validate_capture_receipt;
pub use fetch::{FetchObservationExporter, FetchOptions};
pub use journal::{
    JournalItem, JournalOptions, JournalRecord, JournalRecovery, JsonlObservationExporter,
    recover_runtime_observation_journal,
};
