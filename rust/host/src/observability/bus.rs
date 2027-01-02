//! A runtime observer with paced delivery and deadline-bounded shutdown.
mod ports;
mod worker;
use super::ObservationBoundary;
use super::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationEvent, ObservationExporter};
use crate::core::observability::pipeline::sdk::drain::Checkpoint;
pub use crate::core::observability::pipeline::sdk::drain::{DeliveryMode, ExportRequirement, FlushResult};
pub use crate::core::observability::pipeline::sdk::{
    BusOptions, CaptureReceipt, CaptureStatus, ContentPolicy, LogLevel, ObservationHealth,
};
use crate::core::observability::pipeline::sdk::{LogPoint, Queue};
use crate::{
    Clock, Error,
    agent::clock::System,
    runtime::{self, Observer},
};
pub use ports::ObservationExporterRegistration;
use serde_json::{Map, Value};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;
use worker::Owner;

type Result<T> = std::result::Result<T, DeliveryError>;

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    value
        .lock()
        .map_err(|_| DeliveryError::new("Observation state is unavailable"))
}

fn id<const N: usize>() -> Result<String> {
    runtime::draw::<N>().ok_or_else(|| DeliveryError::new("Could not allocate observation identity"))
}

/// A local exporter. Retains all accepted batches until the last clone is dropped.
#[derive(Default, Clone)]
pub struct MemoryObservationExporter(Arc<Mutex<Vec<ObservationDeliveryBatch>>>);

impl MemoryObservationExporter {
    /// Snapshot delivered events in order.
    pub fn events(&self) -> Result<Vec<ObservationEvent>> {
        Ok(lock(&self.0)?
            .iter()
            .flat_map(|batch| batch.events.iter().cloned())
            .collect())
    }

    /// All accepted batches, including run records and resource metadata.
    pub fn batches(&self) -> Result<Vec<ObservationDeliveryBatch>> {
        Ok(lock(&self.0)?.clone())
    }
}

impl ObservationExporter for MemoryObservationExporter {
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck> {
        lock(&self.0)?.push(batch.clone());
        Ok(batch.acknowledge())
    }
}

/// One privacy-filtered queue and background drain shared by all clones.
/// A full batch starts delivery in a Tokio runtime. Flush for smaller batches.
/// Dropping the last bus or logger stops the worker without waiting for network I/O.
#[derive(Clone)]
pub struct ObservationBus(Arc<Owner>);

impl Observer for ObservationBus {
    fn observe(&mut self, event: &ObservationEvent) -> std::result::Result<(), Error> {
        self.capture(event)
            .map(|_| ())
            .map_err(|error| Error::host(error.message))
    }
}

impl ObservationBus {
    /// One required memory-bound sink. Invalid replies keep their entries without
    /// generating diagnostic events. Use from_exporters for named sink policies.
    pub fn new(options: BusOptions, exporter: impl ObservationExporter) -> Result<Self> {
        let sink = ObservationExporterRegistration::new(
            "exporter",
            exporter,
            ExportRequirement::Required,
            ObservationBoundary::None,
        );
        Ok(Self(Owner::new(Queue::new(options)?, vec![sink])))
    }

    /// Register distinct exporters. Reliable and audit modes need a durable required sink.
    pub fn from_exporters(
        options: BusOptions,
        mode: DeliveryMode,
        sinks: Vec<ObservationExporterRegistration>,
    ) -> Result<Self> {
        let mut queue = Queue::new(options)?;
        queue.configure(mode, sinks.iter().map(|s| (s.info.clone(), s.supported)).collect())?;
        Ok(Self(Owner::new(queue, sinks)))
    }

    /// Synchronously apply privacy and admission rules.
    pub fn capture(&self, event: &ObservationEvent) -> Result<CaptureReceipt> {
        let receipt = lock(&self.0.queue)?.capture(event)?;
        self.0.request()?;
        Ok(receipt)
    }

    /// Deliver earlier critical observations of this run through the required boundary.
    /// Operational checkpoints behave like ordinary capture.
    pub async fn checkpoint(&self, event: &ObservationEvent) -> Result<CaptureReceipt> {
        let (receipt, action) = {
            let mut queue = lock(&self.0.queue)?;
            let receipt = queue.capture(event)?;
            let action = queue.checkpoint(&receipt)?;
            (receipt, action)
        };
        match action {
            Checkpoint::Receipt(value) => {
                self.0.request()?;
                Ok(value)
            }
            Checkpoint::Pending(targets) => {
                let result = self.0.explicit(targets, false).await?;
                lock(&self.0.queue)?.receipt(&receipt.event_id, result)
            }
        }
    }

    /// Snapshot queue occupancy and rejection counters.
    pub fn health(&self) -> Result<ObservationHealth> {
        lock(&self.0.queue)?.health()
    }

    /// Create an independent scoped logger with no initial fields.
    pub fn logger(&self) -> Logger {
        Logger {
            bus: Some(self.clone()),
            fields: Map::new(),
        }
    }

    /// Deliver queued events up to the current snapshot, then flush the sink.
    pub async fn flush(&self) -> Result<FlushResult> {
        self.drain(false).await
    }

    /// Stop admission, finish pending deliveries and shut down the exporter once.
    pub async fn shutdown(&self) -> Result<FlushResult> {
        self.drain(true).await
    }

    async fn drain(&self, closing: bool) -> Result<FlushResult> {
        let targets = lock(&self.0.queue)?.targets(closing)?;
        self.0.explicit(targets, closing).await
    }
}

/// A scoped logger. Cloning before adding a field preserves the parent scope.
/// The default logger discards records without allocating an observation bus.
#[derive(Default)]
pub struct Logger {
    bus: Option<ObservationBus>,
    fields: Map<String, Value>,
}
impl Clone for Logger {
    fn clone(&self) -> Self {
        Self {
            bus: self.bus.clone(),
            fields: self.fields.clone(),
        }
    }
}

impl Logger {
    /// Add or override a field on this logger.
    pub fn field(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }

    /// Capture one log message. Filtered messages produce no receipt and consume no sequence.
    pub fn log(&self, level: LogLevel, message: &str) -> Result<Option<CaptureReceipt>> {
        let Some(bus) = &self.bus else { return Ok(None) };
        let receipt = lock(&bus.0.queue)?.log(level, message, || {
            Ok(LogPoint {
                moment: bus.0.clock.now(),
                id: id::<16>()?,
                sequence: bus.0.sequence.fetch_add(1, Ordering::Relaxed),
                trace_id: id::<16>()?,
                span_id: id::<8>()?,
                fields: self.fields.clone(),
            })
        })?;
        if receipt.is_some() {
            bus.0.request()?;
        }
        Ok(receipt)
    }
}
