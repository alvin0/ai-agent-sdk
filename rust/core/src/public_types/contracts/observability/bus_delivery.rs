//! Core contract schema for `observability/bus-delivery.ts`.

use crate::public_types::contracts::observability::bus_types::MutableHealth;
use crate::public_types::contracts::observability::bus_types::QueueEntry;
use crate::public_types::contracts::observability::types::ObservationExporterRegistration;
use crate::public_types::*;
schema_ref!(host BusQueue => "BusQueue");
schema_ref!(host ExporterPacing => "ExporterPacing"; P1);

record! {
    internal named host DeliveryResources {
        readonly queue: BusQueue => "queue";
        readonly registrations: ReadonlyArray<ObservationExporterRegistration> => "registrations";
        readonly counters: MutableHealth => "counters";
        readonly remove_entry: JsFn<(Arg<symbols::Entry, QueueEntry>, Arg<symbols::Exported, bool>,), Void>
            => "removeEntry";
        readonly record_exporter_failure: JsFn<(Arg<symbols::Registration, ObservationExporterRegistration>,
            Arg<symbols::Error, Unknown>,), Void> => "recordExporterFailure";
        readonly notify_health: JsFn<(), Void> => "notifyHealth";
        readonly pacing: ExporterPacing<String> => "pacing";
        readonly under_pressure: JsFn<(), bool> => "underPressure";
    }
}

union! {
    internal inline host FlushControlExternalUnion {
        AbortSignal(Box<AbortSignal>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host FlushControlYieldBeforeBatchUnion {
        Branch1(Box<Group<JsFn<(), bool>>>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data FlushControlBackgroundUnion {
        Boolean(bool),
        Undefined(Undefined),
    }
}

record! {
    exported named host FlushControl {
        readonly external: FlushControlExternalUnion => "external", "Option::is_none";
        readonly yield_before_batch: FlushControlYieldBeforeBatchUnion => "yieldBeforeBatch", "Option::is_none";
        readonly background: FlushControlBackgroundUnion => "background", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[ExporterPacing]] from "../primitives/background-drain.ts");
        section();
        link(type_only [[ObservationExporterRegistration]] from "./types.ts");
        link(type_only [[FlushOutcome], [MutableHealth], [QueueEntry]] from "./bus-types.ts");
        link(type_only [[BusQueue]] from "./bus-queue.ts");
        section();
        item(DeliveryResources);
        item(FlushControl);
    }
}
