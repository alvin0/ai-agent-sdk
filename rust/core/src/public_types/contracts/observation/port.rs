//! Core contract schema for `observation/port.ts`.

use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::*;

literals! {
    exported named DeliveryMode {
        Operational => "operational",
        Reliable => "reliable",
        Audit => "audit",
    }
}

literals! {
    exported named ObservationBoundary {
        None => "none",
        LocalDurable => "local-durable",
        RemoteAcknowledged => "remote-acknowledged",
    }
}

literals! {
    internal inline CaptureReceiptStatusValue {
        Accepted => "accepted",
        Rejected => "rejected",
        Disabled => "disabled",
    }
}

literals! {
    internal inline CaptureReceiptReasonValue {
        Capacity => "capacity",
        Closed => "closed",
        ProcessorFailed => "processor-failed",
        ExporterUnavailable => "exporter-unavailable",
    }
}

record! {
    exported named data CaptureReceipt {
        readonly event_id: String => "eventId";
        readonly status: CaptureReceiptStatusValue => "status";
        readonly durable: bool => "durable";
        readonly boundary: ObservationBoundary => "boundary";
        readonly reason: CaptureReceiptReasonValue => "reason", "Option::is_none";
    }
}

literals! {
    exported named ObservationSpanName {
        SdkAgentRun => "sdk.agent.run",
        SdkAgentTurn => "sdk.agent.turn",
        SdkModelCall => "sdk.model.call",
        SdkEmbeddingCall => "sdk.embedding.call",
        SdkEmbeddingBatch => "sdk.embedding.batch",
        SdkProviderAttempt => "sdk.provider.attempt",
        SdkToolCall => "sdk.tool.call",
        SdkCompaction => "sdk.compaction",
        SdkHookCall => "sdk.hook.call",
        SdkUserInputWait => "sdk.user.input.wait",
        SdkSkillOperation => "sdk.skill.operation",
        SdkMemoryOperation => "sdk.memory.operation",
        SdkCredentialOperation => "sdk.credential.operation",
        SdkIntegrationRequest => "sdk.integration.request",
    }
}

literals! {
    internal inline OpenObservationSpanInputCorrelationArgument2Value {
        TraceId => "traceId",
        SpanId => "spanId",
        ParentSpanId => "parentSpanId",
        RunId => "runId",
    }
}

record! {
    #[doc = "Optional invocation identifiers accepted when opening an observation span."]
    internal inline data SpanCorrelation {
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly turn_id: String => "turnId", "Option::is_none";
        readonly model_call_id: String => "modelCallId", "Option::is_none";
        readonly attempt_id: String => "attemptId", "Option::is_none";
        readonly tool_call_id: String => "toolCallId", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        readonly session_id: String => "sessionId", "Option::is_none";
    }
}

record! {
    exported named data OpenObservationSpanInput {
        readonly name: ObservationSpanName => "name";
        readonly run_id: String => "runId";
        readonly parent: CorrelationContext => "parent", "Option::is_none";
        readonly correlation: SpanCorrelation as Omit<Partial<CorrelationContext>,
            OpenObservationSpanInputCorrelationArgument2Value> => "correlation", "Option::is_none";
        readonly started_at: String => "startedAt";
        readonly monotonic_ms: f64 => "monotonicMs";
    }
}

record! {
    exported named host ObservationSpan {
        readonly correlation: CorrelationContext => "correlation";
        readonly traceparent: String => "traceparent";
        method end: JsFn<(Arg<symbols::Status, OperationStatus>, Arg<symbols::EndedAt, String>,
            Arg<symbols::MonotonicMs, f64>,), Void> => "end";
    }
}

record! {
    exported named host ObservationPort {
        readonly mode: DeliveryMode => "mode";
        method open_span: JsFn<(Arg<symbols::Input, OpenObservationSpanInput>,), ObservationSpan> => "openSpan";
        method capture: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            CaptureReceipt> => "capture";
        method checkpoint: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,
            OptArg<symbols::Signal, AbortSignal>,), Promise<CaptureReceipt>> => "checkpoint", "Option::is_none";
    }
}

record! {
    exported named data ObservationDeliverySummary {
        readonly mode: DeliveryMode => "mode";
        readonly required_boundary: ObservationBoundary => "requiredBoundary";
        readonly reached_boundary: ObservationBoundary => "reachedBoundary";
        readonly complete: bool => "complete";
        readonly accepted_critical: f64 => "acceptedCritical";
        readonly rejected_critical: f64 => "rejectedCritical";
        readonly pending_critical: f64 => "pendingCritical";
        readonly last_failure: SafeErrorRecord => "lastFailure", "Option::is_none";
    }
}

literals! {
    internal inline ObservationSpanSnapshotEndKeyValue {
        End => "end",
    }
}

record! {
    internal named host ObservationSpanSnapshot extends [ObservationSpan] flatten [base: ObservationSpan] {
        readonly end: Index<ObservationSpan, ObservationSpanSnapshotEndKeyValue> => "end";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationEvent], [OperationStatus], [SafeErrorRecord]] from "./event.ts");
        item(DeliveryMode);
        item(ObservationBoundary);
        item(CaptureReceipt);
    }
}
publish_schema! {
    emit_span {
        item(ObservationSpanName);
        item(OpenObservationSpanInput);
        item(ObservationSpan);
        item(ObservationPort);
        item(ObservationDeliverySummary);
    }
}
publish_schema! {
    emit_snapshot {
        item(ObservationSpanSnapshot);
    }
}
