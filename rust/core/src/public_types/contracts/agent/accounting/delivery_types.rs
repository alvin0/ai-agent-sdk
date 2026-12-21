//! Core contract schema for `agent/accounting/delivery-types.ts`.

use crate::public_types::contracts::agent::accounting::report::RunOperationCounts;
use crate::public_types::contracts::agent::accounting::report::RunUsageReport;
use crate::public_types::contracts::agent::accounting::report::TrackedOperationKind;
use crate::public_types::contracts::observation::context::TraceId;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::port::ObservationDeliverySummary;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::contracts::support_safe::error::SupportSafeError;
use crate::public_types::*;

record! {
    exported named data ToolSourceRunReference {
        readonly source_id: String => "sourceId";
        readonly revision: String => "revision";
    }
}

literals! {
    internal inline RunTerminalRecordKindValue {
        RunTerminalRecord => "run-terminal-record",
    }
}

record! {
    exported named data RunTerminalRecord {
        readonly kind: RunTerminalRecordKindValue => "kind";
        readonly run_id: String => "runId";
        readonly trace_id: TraceId => "traceId";
        readonly started_at: String => "startedAt";
        readonly ended_at: String => "endedAt";
        readonly duration_ms: f64 => "durationMs";
        readonly status: OperationStatus => "status";
        readonly usage: RunUsageReport => "usage";
        readonly model_calls: ReadonlyArray<ModelCallReport> => "modelCalls";
        readonly tool_source_snapshots: ReadonlyArray<ToolSourceRunReference> => "toolSourceSnapshots";
        readonly operation_counts: Readonly<Record<TrackedOperationKind, RunOperationCounts>> => "operationCounts";
        readonly errors: ReadonlyArray<SupportSafeError> => "errors";
    }
}

record! {
    exported named data RunReport extends [RunTerminalRecord] flatten [base: RunTerminalRecord] {
        readonly delivery: ObservationDeliverySummary => "delivery";
    }
}

record! {
    exported named data ObservationDeliveryBatch {
        readonly id: String => "id";
        readonly resource: ObservationResource => "resource";
        readonly events: ReadonlyArray<Bare<ObservationEvent, symbols::ObservationEvent>> => "events";
        readonly run_records: ReadonlyArray<RunTerminalRecord> => "runRecords";
    }
}

record! {
    exported named data ObservationDeliveryAck {
        readonly batch_id: String => "batchId";
        readonly accepted_event_ids: ReadonlyArray<String> => "acceptedEventIds";
        readonly accepted_run_ids: ReadonlyArray<String> => "acceptedRunIds";
    }
}

union! {
    exported named data ObservationExportItem {
        ObservationEvent(Box<Bare<ObservationEvent, symbols::ObservationEvent>>),
        RunTerminalRecord(Box<RunTerminalRecord>),
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelCallReport], [ObservationDeliverySummary], [ObservationEvent],
            [ObservationResource], [OperationStatus], [TraceId]] from "../../observation/index.ts");
        link(type_only [[SupportSafeError]] from "../../support-safe/error.ts");
        link(type_only [[RunOperationCounts], [RunUsageReport], [TrackedOperationKind]] from "./report.ts");
        link(type_export [[SupportSafeError]] from "../../support-safe/error.ts");
        item(ToolSourceRunReference);
        item(RunTerminalRecord);
        item(RunReport);
        item(ObservationDeliveryBatch);
        item(ObservationDeliveryAck);
        item(ObservationExportItem);
    }
}
