//! A runtime observer with explicit flush and shutdown.
use super::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationEvent, ObservationExporter};
pub use crate::core::observability::pipeline::sdk::{
    BusOptions, CaptureReceipt, CaptureStatus, ContentPolicy, LogLevel, ObservationHealth,
};
use crate::core::observability::pipeline::sdk::{LogPoint, Queue};
use crate::{
    Clock, Error,
    agent::clock::System,
    runtime::{self, Observer},
};
use serde_json::{Map, Value};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::time::timeout;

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

/// The result of draining an observation snapshot.
#[derive(Clone, Copy)]
pub struct FlushResult {
    /// All requested events were exported.
    pub complete: bool,
    /// Events acknowledged in this flush.
    pub exported_events: u64,
    /// Remaining events in the queue.
    pub pending_events: u64,
}

struct State<E> {
    queue: Mutex<Queue>,
    serial: tokio::sync::Mutex<Option<FlushResult>>,
    exporter: E,
    clock: System,
    sequence: AtomicU64,
}

/// A bounded, privacy-filtered observer. Clones share one sink and queue.
/// Delivery runs on explicit flush or shutdown. Capture never waits for network I/O.
pub struct ObservationBus<E>(Arc<State<E>>);

impl<E> Clone for ObservationBus<E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<E: ObservationExporter> Observer for ObservationBus<E> {
    fn observe(&mut self, event: &ObservationEvent) -> std::result::Result<(), Error> {
        self.capture(event)
            .map(|_| ())
            .map_err(|error| Error::host(error.message))
    }
}

impl<E: ObservationExporter> ObservationBus<E> {
    /// Start an empty queue with a single exporter.
    pub fn new(options: BusOptions, exporter: E) -> Result<Self> {
        Ok(Self(Arc::new(State {
            queue: Mutex::new(Queue::new(options)?),
            serial: Default::default(),
            exporter,
            clock: Default::default(),
            sequence: AtomicU64::new(1),
        })))
    }

    /// Synchronously apply privacy and admission rules.
    pub fn capture(&self, event: &ObservationEvent) -> Result<CaptureReceipt> {
        lock(&self.0.queue)?.capture(event)
    }

    /// Snapshot queue occupancy and rejection counters.
    pub fn health(&self) -> Result<ObservationHealth> {
        lock(&self.0.queue)?.health()
    }

    /// Create an independent scoped logger with no initial fields.
    pub fn logger(&self) -> Logger<E> {
        Logger {
            bus: self.clone(),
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
        let budget = {
            let queue = lock(&self.0.queue)?;
            if closing { queue.shutdown_ms } else { queue.flush_ms }
        };
        timeout(Duration::from_millis(budget), self.serial(closing))
            .await
            .map_err(|_| DeliveryError::new("Observation delivery timed out"))?
    }

    async fn serial(&self, closing: bool) -> Result<FlushResult> {
        let mut closed = self.0.serial.lock().await;
        if let Some(report) = *closed {
            return Ok(report);
        }
        let targets = lock(&self.0.queue)?.targets(closing)?;
        let before = self.health()?.exported;
        let mut complete = true;
        loop {
            let next = lock(&self.0.queue)?.select(&targets, id::<16>()?)?;
            let Some(selected) = next else {
                break;
            };
            let reply = self.0.exporter.export(&selected.batch).await;
            let at = self.0.clock.now().at;
            if !lock(&self.0.queue)?.settle(selected, reply.ok(), at)? {
                complete = false;
                break;
            }
        }
        complete &= self.0.exporter.flush().await.is_ok();
        let after = self.health()?;
        if closing {
            complete &= self.0.exporter.shutdown().await.is_ok();
            lock(&self.0.queue)?.close()?;
        }
        let report = FlushResult {
            complete,
            exported_events: after.exported.saturating_sub(before),
            pending_events: after.queued_events,
        };
        if closing {
            *closed = Some(report);
        }
        Ok(report)
    }
}

/// A scoped logger. Cloning before adding a field preserves the parent scope.
pub struct Logger<E> {
    bus: ObservationBus<E>,
    fields: Map<String, Value>,
}
impl<E> Clone for Logger<E> {
    fn clone(&self) -> Self {
        Self {
            bus: self.bus.clone(),
            fields: self.fields.clone(),
        }
    }
}

impl<E: ObservationExporter> Logger<E> {
    /// Add or override a field on this logger.
    pub fn field(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }

    /// Capture one log message. Filtered messages produce no receipt and consume no sequence.
    pub fn log(&self, level: LogLevel, message: &str) -> Result<Option<CaptureReceipt>> {
        lock(&self.bus.0.queue)?.log(level, message, || {
            Ok(LogPoint {
                moment: self.bus.0.clock.now(),
                id: id::<16>()?,
                sequence: self.bus.0.sequence.fetch_add(1, Ordering::Relaxed),
                trace_id: id::<16>()?,
                span_id: id::<8>()?,
                fields: self.fields.clone(),
            })
        })
    }
}
