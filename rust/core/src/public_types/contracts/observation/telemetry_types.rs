//! Core contract schema for `observation/telemetry-types.ts`.

use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::*;

literals! {
    exported named ObservationContentPolicy {
        None => "none",
        Metadata => "metadata",
        Redacted => "redacted",
        Full => "full",
    }
}

literals! {
    internal inline ObservationHealthSnapshotStateValue {
        Disabled => "disabled",
        Healthy => "healthy",
        Degraded => "degraded",
        Failed => "failed",
        Closed => "closed",
    }
}

record! {
    exported named data ObservationHealthSnapshot {
        readonly state: ObservationHealthSnapshotStateValue => "state";
        readonly queued_events: f64 => "queuedEvents";
        readonly queued_bytes: f64 => "queuedBytes";
        readonly accepted: f64 => "accepted";
        readonly exported: f64 => "exported";
        readonly dropped_verbose: f64 => "droppedVerbose";
        readonly dropped_normal: f64 => "droppedNormal";
        readonly critical_rejected: f64 => "criticalRejected";
        readonly processor_failures: f64 => "processorFailures";
        readonly exporter_failures: f64 => "exporterFailures";
        readonly flush_timeouts: f64 => "flushTimeouts";
        readonly last_export_at: String => "lastExportAt", "Option::is_none";
        readonly last_failure: SafeErrorRecord => "lastFailure", "Option::is_none";
    }
}

union! {
    internal inline data ObservationProcessorTransformResultUnion {
        ObservationEvent(Box<Bare<ObservationEvent, symbols::ObservationEvent>>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ObservationProcessor {
        readonly id: String => "id";
        method transform: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            ObservationProcessorTransformResultUnion> => "transform";
    }
}

record! {
    exported named host ContentRedactor {
        readonly id: String => "id";
        method redact: JsFn<(Arg<symbols::Value, String>, Arg<symbols::Path, ReadonlyArray<String>>,),
            String> => "redact";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationEvent], [SafeErrorRecord]] from "./event.ts");
        item(ObservationContentPolicy);
        item(ObservationHealthSnapshot);
        item(ObservationProcessor);
        item(ContentRedactor);
    }
}
