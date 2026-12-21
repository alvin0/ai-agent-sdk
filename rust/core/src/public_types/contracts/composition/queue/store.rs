//! Core contract schema for `composition/queue/store.ts`.

use crate::public_types::contracts::agent::accounting::delivery_types::RunTerminalRecord;
use crate::public_types::contracts::composition::queue::types::DeliveryQueueEntry;
use crate::public_types::contracts::composition::queue::types::DeliveryQueueSnapshot;
use crate::public_types::contracts::composition::queue::types::QueueAdmission;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::*;

literals! {
    internal inline DeliveryQueueOptionsContentValue {
        None => "none",
        Metadata => "metadata",
    }
}

record! {
    exported named data DeliveryQueueOptions {
        readonly content: DeliveryQueueOptionsContentValue => "content", "Option::is_none";
        readonly max_events: f64 => "maxEvents", "Option::is_none";
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
        readonly max_batch_events: f64 => "maxBatchEvents", "Option::is_none";
        readonly max_batch_bytes: f64 => "maxBatchBytes", "Option::is_none";
    }
}

record! {
    exported named host DeliveryQueueStoreHooks {
        readonly on_evict: JsFn<(Arg<symbols::Entry, DeliveryQueueEntry>,), Void> => "onEvict", "Option::is_none";
        readonly retain: bool => "retain", "Option::is_none";
    }
}

literals! {
    internal inline DeliveryQueueStoreStatsResultArgument2Value {
        Entries => "entries",
    }
}

record! {
    exported named host DeliveryQueueStore {
        readonly is_closed: bool => "isClosed";
        readonly batch_envelope_bytes: f64 => "batchEnvelopeBytes";
        method has_batch_backlog: JsFn<(), bool> => "hasBatchBacklog";
        method under_pressure: JsFn<(Arg<symbols::Fraction, f64>,), bool> => "underPressure";
        method has_no_backlog: JsFn<(), bool> => "hasNoBacklog";
        method contains: JsFn<(Arg<symbols::Entry, DeliveryQueueEntry>,), bool> => "contains";
        method admit_event: JsFn<(Arg<symbols::Input, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            QueueAdmission> => "admitEvent";
        method active_entries: JsFn<(OptArg<symbols::Limit, f64>,), ReadonlyArray<DeliveryQueueEntry>> =>
            "activeEntries";
        method unprotected_entries: JsFn<(Arg<symbols::Limit, f64>,), ReadonlyArray<DeliveryQueueEntry>> =>
            "unprotectedEntries";
        method run_entries: JsFn<(Arg<symbols::RunId, String>, OptArg<symbols::ThroughSequence, f64>,),
            ReadonlyArray<DeliveryQueueEntry>> => "runEntries";
        method stats: JsFn<(), Omit<DeliveryQueueSnapshot, DeliveryQueueStoreStatsResultArgument2Value>> => "stats";
        method snapshot: JsFn<(), DeliveryQueueSnapshot> => "snapshot";
        method protect: JsFn<(Arg<symbols::Entries, ReadonlyArray<DeliveryQueueEntry>>,), Void> => "protect";
        method unprotect: JsFn<(Arg<symbols::Entries, ReadonlyArray<DeliveryQueueEntry>>,), Void> => "unprotect";
        method remove: JsFn<(Arg<symbols::Entries, ReadonlyArray<DeliveryQueueEntry>>,), Void> => "remove";
        method seal: JsFn<(), Void> => "seal";
    }
}

record! {
    internal inline host DeliveryQueueStoreFields {
        readonly content: DeliveryQueueOptionsContentValue => "content";
        readonly max_batch_events: f64 => "maxBatchEvents";
        readonly max_batch_bytes: f64 => "maxBatchBytes";
        private_readonly admit_record: JsFn<(Arg<symbols::Record, RunTerminalRecord>,), QueueAdmission> =>
            "admitRecord";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationEvent]] from "../../observation/index.ts");
        section();
        link(type_only [[RuntimeObservationResource]] from "../delivery/resource.ts");
        section();
        link(type_only [[RunTerminalRecord]] from "../exporter/delivery-types.ts");
        link(type_only [[DeliveryStaging]] from "../delivery/staging.ts");
        link(type_only [[DeliveryQueueEntry], [DeliveryQueueSnapshot], [QueueAdmission]] from "./types.ts");
        item(DeliveryQueueOptions);
        item(DeliveryQueueStoreHooks);
        item(DeliveryQueueStore);
        section();
        fields(DeliveryQueueStoreFields);
    }
}
