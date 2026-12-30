use super::*;
use crate::core::observability::pipeline::sdk::drain::Destination;
use std::pin::Pin;

type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

trait Sink: Send + Sync {
    fn send<'a>(&'a self, batch: &'a ObservationDeliveryBatch) -> Reply<'a, ExportAck>;
    fn finish(&self, closing: bool) -> Reply<'_, ()>;
}

impl<T: ObservationExporter> Sink for T {
    fn send<'a>(&'a self, batch: &'a ObservationDeliveryBatch) -> Reply<'a, ExportAck> {
        Box::pin(self.export(batch))
    }
    fn finish(&self, closing: bool) -> Reply<'_, ()> {
        if closing {
            Box::pin(self.shutdown())
        } else {
            Box::pin(self.flush())
        }
    }
}

/// An independently acknowledged destination. Exporters are called in registration
/// order, with shutdown in reverse order. Construction validates id and durability.
pub struct ObservationExporterRegistration {
    pub(super) info: Destination,
    pub(super) supported: bool,
    sink: Box<dyn Sink>,
}

impl ObservationExporterRegistration {
    /// Register an exporter under a stable identifier, declaring its checkpoint contract.
    pub fn new(
        id: impl Into<String>,
        sink: impl ObservationExporter,
        requirement: ExportRequirement,
        boundary: ObservationBoundary,
    ) -> Self {
        Self {
            info: Destination {
                id: id.into(),
                requirement,
                boundary,
            },
            supported: sink.supports_boundary(boundary),
            sink: Box::new(sink),
        }
    }

    pub(super) async fn deliver(&self, batch: &ObservationDeliveryBatch, until: Instant) -> Option<ExportAck> {
        tokio::time::timeout_at(until, self.sink.send(batch)).await.ok()?.ok()
    }

    pub(super) async fn finish(&self, closing: bool, until: Instant) -> bool {
        // Even after a deadline, poll each shutdown once to release resources.
        let result = tokio::time::timeout_at(until, self.sink.finish(closing)).await;
        matches!(result, Ok(Ok(()))) && Instant::now() < until
    }
}
