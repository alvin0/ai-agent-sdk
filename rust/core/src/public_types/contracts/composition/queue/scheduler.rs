//! Core contract schema for `composition/queue/scheduler.ts`.

use crate::public_types::contracts::composition::delivery::checkpoint::BatchCheckpointReport;
use crate::public_types::contracts::observation::port::ObservationBoundary;
use crate::public_types::contracts::primitives::background_drain::BackgroundDrainRequest;
use crate::public_types::*;
schema_ref!(host RuntimeResources => "RuntimeResources");

literals! {
    internal inline QueueFlushReportStatusValue {
        Complete => "complete",
        RequiredComplete => "required-complete",
        Incomplete => "incomplete",
        TimedOut => "timed-out",
        Aborted => "aborted",
        Closed => "closed",
    }
}

record! {
    exported named data QueueFlushReport {
        readonly status: QueueFlushReportStatusValue => "status";
        readonly required_complete: bool => "requiredComplete";
        readonly complete: bool => "complete";
        readonly reached_boundary: ObservationBoundary => "reachedBoundary";
        readonly target_items: f64 => "targetItems";
        readonly pending_required: f64 => "pendingRequired";
        readonly pending_items: f64 => "pendingItems";
        readonly batches: ReadonlyArray<BatchCheckpointReport> => "batches";
    }
}

record! {
    exported named data DeliverySchedulerHealth {
        readonly exported: f64 => "exported";
        readonly exporter_failures: f64 => "exporterFailures";
        readonly flush_timeouts: f64 => "flushTimeouts";
        readonly required_failure: bool => "requiredFailure";
        readonly last_export_at: String => "lastExportAt", "Option::is_none";
    }
}

record! {
    exported named host DeliverySchedulerRuntime {
        readonly resources: RuntimeResources => "resources";
        readonly drain_timeout_ms: f64 => "drainTimeoutMs", "Option::is_none";
    }
}

alias! {
    exported DrainRequest = BackgroundDrainRequest;
}

union! {
    internal inline data DeliveryQueueSchedulerCheckpointRunThroughSequenceUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

record! {
    exported named host DeliveryQueueScheduler {
        method request_drain: JsFn<(OptArg<symbols::Request, DrainRequest>,), Void> => "requestDrain";
        method flush: JsFn<(Arg<symbols::DeadlineAt, f64>, OptArg<symbols::Caller, AbortSignal>,),
            Promise<QueueFlushReport>> => "flush";
        method checkpoint_run: JsFn<(Arg<symbols::RunId, String>, Arg<symbols::ThroughSequence,
            DeliveryQueueSchedulerCheckpointRunThroughSequenceUnion>, Arg<symbols::DeadlineAt, f64>,
            OptArg<symbols::Caller, AbortSignal>,), Promise<QueueFlushReport>> => "checkpointRun";
        method stop_admission: JsFn<(), Void> => "stopAdmission";
        method seal: JsFn<(), Void> => "seal";
        method health: JsFn<(), DeliverySchedulerHealth> => "health";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationBoundary]] from "../../observation/index.ts");
        section();
        binding([type BatchCheckpointReport] "");
        section();
        link(type_only [[RuntimeObservationResource]] from "../delivery/resource.ts");
        link(type_only [[RuntimeObservationExporterRegistration]] from "../exporter/types.ts");
        link(type_only [[DeliveryQueueStore]] from "./store.ts");
        section();
        binding([type BackgroundDrainRequest] "");
        section();
        item(QueueFlushReport);
        item(DeliverySchedulerHealth);
        item(DeliverySchedulerRuntime);
        item(DrainRequest);
        section();
        item(DeliveryQueueScheduler);
    }
}
