//! Core contract schema for `composition/delivery/checkpoint.ts`.

use crate::public_types::contracts::observation::port::ObservationBoundary;
use crate::public_types::*;
schema_ref!(data DeliveryAttemptReport [DeliveryAttemptReport] => "DeliveryAttemptReport");

literals! {
    internal inline ExporterCheckpointReportRequirementValue {
        Required => "required",
        BestEffort => "best-effort",
    }
}

record! {
    exported named data ExporterCheckpointReport {
        readonly exporter_index: f64 => "exporterIndex";
        readonly requirement: ExporterCheckpointReportRequirementValue => "requirement";
        readonly selected_boundary: ObservationBoundary => "selectedBoundary";
        readonly delivery: DeliveryAttemptReport => "delivery";
    }
}

literals! {
    internal inline BatchCheckpointReportStatusValue {
        Complete => "complete",
        RequiredComplete => "required-complete",
        Incomplete => "incomplete",
        Closed => "closed",
    }
}

record! {
    exported named data BatchCheckpointReport {
        readonly status: BatchCheckpointReportStatusValue => "status";
        readonly required_complete: bool => "requiredComplete";
        readonly complete: bool => "complete";
        readonly reached_boundary: ObservationBoundary => "reachedBoundary";
        readonly exporters: ReadonlyArray<ExporterCheckpointReport> => "exporters";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationBoundary]] from "../../observation/index.ts");
        link(type_only [[RuntimeResources]] from "../../platform/resources.ts");
        section();
        link(type_only [[ObservationDeliveryBatch]] from "../exporter/delivery-types.ts");
        link(type_only [[RuntimeObservationExporterRegistration]] from "../exporter/types.ts");
        link(type_only [[DeliveryAttemptReport]] from "./attempt.ts");
        item(ExporterCheckpointReport);
        item(BatchCheckpointReport);
    }
}
