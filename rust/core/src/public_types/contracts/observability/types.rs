//! Core contract schema for `observability/types.ts`.

use crate::public_types::contracts::logging::types::LogLevel;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::port::CaptureReceipt;
use crate::public_types::contracts::observation::port::ObservationBoundary;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::observation::telemetry_types::ContentRedactor;
use crate::public_types::contracts::observation::telemetry_types::ObservationContentPolicy;
use crate::public_types::contracts::observation::telemetry_types::ObservationHealthSnapshot;
use crate::public_types::contracts::observation::telemetry_types::ObservationProcessor;
use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);

record! {
    exported named data ObservationBatch {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly batch_id: String => "batchId";
        readonly created_at: String => "createdAt";
        readonly events: ReadonlyArray<Bare<ObservationEvent, symbols::ObservationEvent>> => "events";
    }
}

record! {
    exported named data ExportAck {
        readonly batch_id: String => "batchId";
        readonly accepted: bool => "accepted";
        readonly retryable: bool => "retryable";
    }
}

union! {
    internal inline host ObservationExporterStageResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host ObservationExporter {
        readonly id: String => "id";
        #[doc = "Boundaries this exporter can honestly reach. Omission means memory-only."]
        readonly supported_boundaries: ReadonlyArray<ObservationBoundary> => "supportedBoundaries", "Option::is_none";
        #[doc = "Start local staging synchronously after privacy processing and queue"]
        #[doc = "acceptance. Any returned promise is completed by `export`; it is not a"]
        #[doc = "durability claim and capture never awaits it."]
        method stage: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            ObservationExporterStageResultUnion> => "stage", "Option::is_none";
        method export: JsFn<(Arg<symbols::Batch, ObservationBatch>, Arg<symbols::Signal, AbortSignal>,),
            Promise<ExportAck>> => "export";
        method shutdown: JsFn<(Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "shutdown", "Option::is_none";
    }
}

literals! {
    internal inline ObservationExporterRegistrationRequirementValue {
        Required => "required",
        BestEffort => "best-effort",
    }
}

record! {
    exported named host ObservationExporterRegistration {
        readonly exporter: ObservationExporter => "exporter";
        readonly requirement: ObservationExporterRegistrationRequirementValue => "requirement";
        readonly boundary: ObservationBoundary => "boundary";
    }
}

record! {
    exported named data FlushResult {
        readonly complete: bool => "complete";
        readonly exported_events: f64 => "exportedEvents";
        readonly pending_events: f64 => "pendingEvents";
        readonly rejected_critical: f64 => "rejectedCritical";
        readonly timed_out: bool => "timedOut";
    }
}

literals! {
    internal inline LoggerContextInvocationArgument2Value {
        Correlation => "correlation",
        Resource => "resource",
        Scope => "scope",
    }
}

record! {
    exported named host LoggerContext {
        readonly invocation: Pick<ModelInvocationContext, LoggerContextInvocationArgument2Value> =>
            "invocation", "Option::is_none";
        readonly correlation: CorrelationContext => "correlation", "Option::is_none";
        readonly resource: ObservationResource => "resource", "Option::is_none";
        readonly fields: Readonly<JsonObject> => "fields", "Option::is_none";
    }
}

literals! {
    internal inline ObservabilityOptionsModeKeyValue {
        Mode => "mode",
    }
}

literals! {
    internal inline ObservabilityOptionsResourceValueArgument2Value {
        SdkName => "sdkName",
    }
}

literals! {
    internal inline ObservabilityOptionsOpenSpanKeyValue {
        OpenSpan => "openSpan",
    }
}

record! {
    exported named host ObservabilityOptions {
        readonly mode: Index<ObservationPort, ObservabilityOptionsModeKeyValue> => "mode", "Option::is_none";
        readonly resource: Partial<Omit<ObservationResource,
            ObservabilityOptionsResourceValueArgument2Value>> => "resource", "Option::is_none";
        readonly exporters: ReadonlyArray<ObservationExporterRegistration> => "exporters", "Option::is_none";
        readonly processors: ReadonlyArray<ObservationProcessor> => "processors", "Option::is_none";
        readonly content: ObservationContentPolicy => "content", "Option::is_none";
        readonly redactors: ReadonlyArray<ContentRedactor> => "redactors", "Option::is_none";
        readonly include_error_stacks: bool => "includeErrorStacks", "Option::is_none";
        readonly minimum_log_level: LogLevel => "minimumLogLevel", "Option::is_none";
        readonly max_queue_events: f64 => "maxQueueEvents", "Option::is_none";
        readonly max_queue_bytes: f64 => "maxQueueBytes", "Option::is_none";
        readonly max_batch_events: f64 => "maxBatchEvents", "Option::is_none";
        readonly max_batch_bytes: f64 => "maxBatchBytes", "Option::is_none";
        readonly flush_timeout_ms: f64 => "flushTimeoutMs", "Option::is_none";
        readonly shutdown_timeout_ms: f64 => "shutdownTimeoutMs", "Option::is_none";
        readonly on_health_change: JsFn<(Arg<symbols::Health, ObservationHealthSnapshot>,), Void> =>
            "onHealthChange", "Option::is_none";
        #[doc = "Optional synchronous tracing backend; invalid spans fall back to core IDs."]
        readonly open_span: Index<ObservationPort, ObservabilityOptionsOpenSpanKeyValue> => "openSpan",
            "Option::is_none";
    }
}

record! {
    exported named host Observability extends [ObservationPort] flatten [base: ObservationPort] {
        readonly resource: ObservationResource => "resource";
        method checkpoint: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,
            OptArg<symbols::Signal, AbortSignal>,), Promise<CaptureReceipt>> => "checkpoint";
        method logger: JsFn<(OptArg<symbols::Context, LoggerContext>,), SdkLogger> => "logger";
        method health: JsFn<(), ObservationHealthSnapshot> => "health";
        method flush: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<FlushResult>> => "flush";
        method shutdown: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<FlushResult>> => "shutdown";
    }
}

union! {
    internal inline data TraceProjectionParentSpanIdUnion {
        String(String),
        Null(Null),
    }
}

record! {
    exported named data TraceProjection {
        readonly event_id: String => "eventId";
        readonly name: String => "name";
        readonly phase: String => "phase";
        readonly trace_id: String => "traceId";
        readonly span_id: String => "spanId";
        readonly parent_span_id: TraceProjectionParentSpanIdUnion => "parentSpanId";
        readonly status: String => "status", "Option::is_none";
        readonly duration_ms: f64 => "durationMs", "Option::is_none";
    }
}

record! {
    exported named data LogProjection {
        readonly event_id: String => "eventId";
        readonly level: LogLevel => "level";
        readonly message: String => "message";
        readonly fields: JsonObject => "fields";
        readonly trace_id: String => "traceId";
        readonly span_id: String => "spanId";
    }
}

record! {
    exported named data MetricProjection {
        readonly name: String => "name";
        readonly value: f64 => "value";
        readonly attributes: JsonObject => "attributes";
    }
}

publish_schema! {
    emit {
        link(mixed [[type JsonObject]] from "../primitives/index.ts");
        link(mixed [[type CaptureReceipt], [type CorrelationContext], [type ModelInvocationContext], [type
            ObservationBoundary], [type ObservationEvent], [type ObservationPort], [type
            ObservationResource]] from "../observation/index.ts");
        link(type_only [[LogLevel], [SdkLogger]] from "../logging/types.ts");
        link(type_only [[ContentRedactor], [ObservationContentPolicy], [ObservationHealthSnapshot],
            [ObservationProcessor]] from "../observation/telemetry-types.ts");
        link(type_export [[IntegrationOperationEvidenceFields], [LogLevel], [SdkLogger]] from "../logging/types.ts");
        link(type_export [[ContentRedactor], [ObservationContentPolicy], [ObservationHealthSnapshot],
            [ObservationProcessor]] from "../observation/telemetry-types.ts");
        item(ObservationBatch);
        item(ExportAck);
        item(ObservationExporter);
        item(ObservationExporterRegistration);
        item(FlushResult);
        item(LoggerContext);
        item(ObservabilityOptions);
        item(Observability);
        item(TraceProjection);
        item(LogProjection);
        item(MetricProjection);
    }
}
