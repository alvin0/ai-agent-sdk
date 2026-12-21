//! Core contract schema for `composition/observation/port.ts`.

use crate::public_types::contracts::agent::accounting::delivery_types::RunTerminalRecord;
use crate::public_types::contracts::composition::queue::scheduler::QueueFlushReport;
use crate::public_types::contracts::composition::queue::store::DeliveryQueueOptions;
use crate::public_types::contracts::logging::types::LogLevel;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::port::CaptureReceipt;
use crate::public_types::contracts::observation::port::DeliveryMode;
use crate::public_types::contracts::observation::port::ObservationBoundary;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::port::ObservationSpan;
use crate::public_types::contracts::observation::port::OpenObservationSpanInput;
use crate::public_types::contracts::observation::telemetry_types::ContentRedactor;
use crate::public_types::contracts::observation::telemetry_types::ObservationProcessor;
use crate::public_types::*;
native_use!(crate::public_types::contracts::composition::queue::types::QueueAdmission as QueueAdmissionContract);
use crate::public_types::contracts::composition::logging::logger::RuntimeLoggerContext;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::context::CorrelationContext;
schema_ref!(data DiagnosticRingOptions [DiagnosticRingOptions] => "DiagnosticRingOptions");
schema_ref!(data DiagnosticRingSnapshot [DiagnosticRingSnapshot] => "DiagnosticRingSnapshot");
schema_ref!(data RuntimeObservationResource [RuntimeObservationResource] => "RuntimeObservationResource");
schema_ref!(data RuntimeObservationHealthSnapshot [RuntimeObservationHealthSnapshot] =>
    "RuntimeObservationHealthSnapshot"
);
projected_ref!(ImportedQueueAdmission => "QueueAdmission" from "../queue/types.ts" = QueueAdmissionContract);
schema_ref!(host StagingFailure => "StagingFailure");

literals! {
    internal inline RuntimeObservationPortOptionsDiagnosticMaxEventsKeyValue {
        MaxEvents => "maxEvents",
    }
}

literals! {
    internal inline RuntimeObservationPortOptionsDiagnosticMaxBytesKeyValue {
        MaxBytes => "maxBytes",
    }
}

record! {
    exported named host RuntimeObservationPortOptions extends [DeliveryQueueOptions] flatten [base:
        DeliveryQueueOptions] {
        readonly mode: DeliveryMode => "mode", "Option::is_none";
        readonly flush_timeout_ms: f64 => "flushTimeoutMs", "Option::is_none";
        readonly shutdown_timeout_ms: f64 => "shutdownTimeoutMs", "Option::is_none";
        readonly diagnostic_max_events: Index<DiagnosticRingOptions,
            RuntimeObservationPortOptionsDiagnosticMaxEventsKeyValue> => "diagnosticMaxEvents", "Option::is_none";
        readonly diagnostic_max_bytes: Index<DiagnosticRingOptions,
            RuntimeObservationPortOptionsDiagnosticMaxBytesKeyValue> => "diagnosticMaxBytes", "Option::is_none";
        readonly minimum_log_level: LogLevel => "minimumLogLevel", "Option::is_none";
        readonly processors: ReadonlyArray<ObservationProcessor> => "processors", "Option::is_none";
        readonly redactors: ReadonlyArray<ContentRedactor> => "redactors", "Option::is_none";
        readonly include_error_stacks: bool => "includeErrorStacks", "Option::is_none";
        readonly open_span: JsFn<(Arg<symbols::Input, OpenObservationSpanInput>,), ObservationSpan> =>
            "openSpan", "Option::is_none";
    }
}

literals! {
    internal inline TerminalCheckpointResultStatusValue {
        Accepted => "accepted",
        Rejected => "rejected",
        Closed => "closed",
    }
}

literals! {
    internal inline TerminalCheckpointResultReasonValue {
        Capacity => "capacity",
        Closed => "closed",
        ExporterUnavailable => "exporter-unavailable",
    }
}

record! {
    exported named data TerminalCheckpointResult {
        readonly run_id: String => "runId";
        readonly status: TerminalCheckpointResultStatusValue => "status";
        readonly durable: bool => "durable";
        readonly boundary: ObservationBoundary => "boundary";
        readonly reason: TerminalCheckpointResultReasonValue => "reason", "Option::is_none";
        readonly delivery: QueueFlushReport => "delivery", "Option::is_none";
    }
}

record! {
    exported named data RuntimeDiagnosticSnapshot extends [DiagnosticRingSnapshot] flatten [base:
        DiagnosticRingSnapshot] {
        readonly resource: RuntimeObservationResource => "resource";
        readonly observation_health: RuntimeObservationHealthSnapshot => "observationHealth";
    }
}

record! {
    internal inline data RuntimeObservationPortIntegrationEvidenceSnapshotResultValueShape {
        mutable accepted: f64 => "accepted";
        mutable filtered: f64 => "filtered";
        mutable dropped: f64 => "dropped";
        mutable rejected: f64 => "rejected";
    }
}

record! {
    exported named host RuntimeObservationPort extends [ObservationPort] flatten [base: ObservationPort] {
        method checkpoint: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,
            OptArg<symbols::Signal, AbortSignal>,), Promise<CaptureReceipt>> => "checkpoint";
        method admit_terminal: JsFn<(Arg<symbols::Record, RunTerminalRecord>,), ImportedQueueAdmission> =>
            "admitTerminal";
        method checkpoint_terminal: JsFn<(Arg<symbols::Record, RunTerminalRecord>, OptArg<symbols::Signal,
            AbortSignal>,), Promise<TerminalCheckpointResult>> => "checkpointTerminal";
        method flush: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<QueueFlushReport>> => "flush";
        method flush_until: JsFn<(Arg<symbols::DeadlineAt, f64>,), Promise<QueueFlushReport>> => "flushUntil";
        method diagnostics: JsFn<(), RuntimeDiagnosticSnapshot> => "diagnostics";
        method health: JsFn<(), RuntimeObservationHealthSnapshot> => "health";
        method logger: JsFn<(OptArg<symbols::Context, RuntimeLoggerContext>,), SdkLogger> => "logger";
        method correlated_logger: JsFn<(Arg<symbols::Correlation, CorrelationContext>,
            OptArg<symbols::Context, RuntimeLoggerContext>,), SdkLogger> => "correlatedLogger";
        method integration_evidence_snapshot: JsFn<(),
            Readonly<RuntimeObservationPortIntegrationEvidenceSnapshotResultValueShape>> =>
            "integrationEvidenceSnapshot";
        method staging_failure_snapshot: JsFn<(), ReadonlyArray<StagingFailure>> => "stagingFailureSnapshot";
        method observation_deadline: JsFn<(Arg<symbols::SharedDeadlineAt, f64>,), f64> => "observationDeadline";
        method stop_admission: JsFn<(), Void> => "stopAdmission";
        method seal: JsFn<(), Void> => "seal";
    }
}

record! {
    internal inline host RuntimeObservationPortFields {
        readonly resource: RuntimeObservationResource => "resource";
        readonly mode: DeliveryMode => "mode";
        readonly required_boundary: ObservationBoundary => "requiredBoundary";
    }
}

publish_schema! {
    emit {
        binding([type CaptureReceipt] ",");
        binding([type DeliveryMode] ",");
        binding([type ObservationBoundary] ",");
        binding([type ObservationEvent] ",");
        binding([type ObservationPort] ",");
        binding([type ObservationSpan] ",");
        binding([type OpenObservationSpanInput] ",");
        binding([type CorrelationContext] "");
        section();
        binding([type DiagnosticRingOptions] ",");
        binding([type DiagnosticRingSnapshot] "");
        section();
        link(type_only [[RunTerminalRecord]] from "../exporter/delivery-types.ts");
        link(type_only [[RuntimeObservationExporterRegistration]] from "../exporter/types.ts");
        section();
        binding([type StagingFailure] "");
        section();
        link(type_only [[RuntimeObservationResource]] from "../delivery/resource.ts");
        section();
        binding([type QueueFlushReport] "");
        section();
        binding([type DeliveryQueueOptions] "");
        section();
        binding([type RuntimeLoggerContext] "");
        section();
        link(type_only [[LogLevel], [SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ContentRedactor], [ObservationProcessor]] from "../../observation/telemetry-types.ts");
        section();
        link(type_only [[RuntimeObservationHealthSnapshot]] from "./health.ts");
        item(RuntimeObservationPortOptions);
        item(TerminalCheckpointResult);
        item(RuntimeDiagnosticSnapshot);
        item(RuntimeObservationPort);
        section();
        fields(RuntimeObservationPortFields);
    }
}
