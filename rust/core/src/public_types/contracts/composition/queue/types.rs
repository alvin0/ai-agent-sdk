//! Core contract schema for `composition/queue/types.ts`.

use crate::public_types::contracts::agent::accounting::delivery_types::ObservationExportItem;
use crate::public_types::contracts::agent::accounting::delivery_types::RunTerminalRecord;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::ObservationPriority;
use crate::public_types::*;

literals! {
    internal inline DeliveryQueueEntryKindValue {
        Event => "event",
        RunRecord => "run-record",
    }
}

record! {
    exported named data DeliveryQueueEntry {
        readonly ordinal: f64 => "ordinal";
        readonly kind: DeliveryQueueEntryKindValue => "kind";
        readonly id: String => "id";
        readonly run_id: String => "runId";
        readonly sequence: f64 => "sequence", "Option::is_none";
        readonly priority: ObservationPriority => "priority";
        readonly bytes: f64 => "bytes";
        readonly item: ObservationExportItem => "item";
    }
}

literals! {
    internal inline QueueAdmissionStatusValue {
        Accepted => "accepted",
        Existing => "existing",
        Rejected => "rejected",
        Closed => "closed",
    }
}

literals! {
    internal inline QueueAdmissionReasonValue {
        Capacity => "capacity",
        BatchCapacity => "batch-capacity",
        Closed => "closed",
        ProcessorFailed => "processor-failed",
    }
}

record! {
    exported named data QueueAdmission {
        readonly status: QueueAdmissionStatusValue => "status";
        readonly reason: QueueAdmissionReasonValue => "reason", "Option::is_none";
        readonly entry: DeliveryQueueEntry => "entry", "Option::is_none";
    }
}

record! {
    exported named data DeliveryQueueSnapshot {
        readonly queued_items: f64 => "queuedItems";
        readonly queued_bytes: f64 => "queuedBytes";
        readonly evicted_verbose: f64 => "evictedVerbose";
        readonly evicted_normal: f64 => "evictedNormal";
        readonly evicted_bytes: f64 => "evictedBytes";
        readonly critical_rejected: f64 => "criticalRejected";
        readonly accepted: f64 => "accepted";
        readonly entries: ReadonlyArray<DeliveryQueueEntry> => "entries";
    }
}

alias! {
    exported DeliveryQueueEvent = Bare<ObservationEvent, symbols::ObservationEvent>;
}

alias! {
    exported DeliveryQueueRecord = RunTerminalRecord;
}

publish_schema! {
    emit {
        link(type_only [[ObservationEvent], [ObservationPriority]] from "../../observation/index.ts");
        link(type_only [[ObservationExportItem], [RunTerminalRecord]] from "../exporter/delivery-types.ts");
        item(DeliveryQueueEntry);
        item(QueueAdmission);
        item(DeliveryQueueSnapshot);
        item(DeliveryQueueEvent);
        item(DeliveryQueueRecord);
    }
}
