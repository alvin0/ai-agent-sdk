//! Core contract schema for `observation/event.ts`.

use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);

literals! {
    exported named ObservationPriority {
        Critical => "critical",
        Normal => "normal",
        Verbose => "verbose",
    }
}

literals! {
    exported named ObservationPhase {
        Start => "start",
        End => "end",
        Point => "point",
    }
}

literals! {
    exported named OperationStatus {
        Success => "success",
        Error => "error",
        Aborted => "aborted",
        Rejected => "rejected",
        Unknown => "unknown",
    }
}

record! {
    exported named data ObservationResourceInput {
        readonly service_name: String => "serviceName", "Option::is_none";
        readonly service_version: String => "serviceVersion", "Option::is_none";
        readonly environment: String => "environment", "Option::is_none";
        readonly attributes: Readonly<Record<String, JsonValue>> => "attributes", "Option::is_none";
    }
}

literals! {
    internal inline ObservationResourceSdkNameValue {
        AiAgentSdk => "ai-agent-sdk",
    }
}

literals! {
    internal inline ObservationResourceRuntimeValue {
        Browser => "browser",
        Edge => "edge",
        Node => "node",
        Unknown => "unknown",
    }
}

record! {
    exported named data ObservationResource {
        readonly sdk_name: ObservationResourceSdkNameValue => "sdkName";
        readonly sdk_version: String => "sdkVersion";
        readonly service_name: String => "serviceName", "Option::is_none";
        readonly service_version: String => "serviceVersion", "Option::is_none";
        readonly runtime: ObservationResourceRuntimeValue => "runtime";
        readonly runtime_id: String => "runtimeId", "Option::is_none";
        readonly environment: String => "environment", "Option::is_none";
        readonly attributes: Readonly<Record<String, JsonValue>> => "attributes", "Option::is_none";
    }
}

literals! {
    exported named ObservationEventName {
        SdkAgentRun => "sdk.agent.run",
        SdkAgentTurn => "sdk.agent.turn",
        SdkModelCall => "sdk.model.call",
        SdkEmbeddingCall => "sdk.embedding.call",
        SdkEmbeddingBatch => "sdk.embedding.batch",
        SdkProviderAttempt => "sdk.provider.attempt",
        SdkProviderRetryScheduled => "sdk.provider.retry.scheduled",
        SdkToolCall => "sdk.tool.call",
        SdkCompaction => "sdk.compaction",
        SdkHookCall => "sdk.hook.call",
        SdkUserInputWait => "sdk.user.input.wait",
        SdkSkillOperation => "sdk.skill.operation",
        SdkMemoryOperation => "sdk.memory.operation",
        SdkCredentialOperation => "sdk.credential.operation",
        SdkIntegrationRequest => "sdk.integration.request",
        SdkObserverFailure => "sdk.observer.failure",
        SdkExporterState => "sdk.exporter.state",
        SdkLog => "sdk.log",
    }
}

generic_record! {
    exported named data ObservationEvent<Name (Name2) [ObservationEventName] [ObservationEventName], Data
        (Data) [JsonObject] [JsonObject]> {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly event_id: String => "eventId";
        readonly sequence: f64 => "sequence";
        readonly name: Name => "name";
        readonly phase: ObservationPhase => "phase";
        readonly occurred_at: String => "occurredAt";
        readonly monotonic_ms: f64 => "monotonicMs";
        readonly priority: ObservationPriority => "priority";
        readonly resource: ObservationResource => "resource";
        readonly correlation: CorrelationContext => "correlation";
        readonly data: Data => "data";
    }
}

record! {
    exported named data SafeErrorRecord {
        readonly r#type: String => "type";
        readonly message: String => "message";
        readonly code: String => "code", "Option::is_none";
        readonly retryable: bool => "retryable", "Option::is_none";
        readonly status: f64 => "status", "Option::is_none";
        readonly cause_types: ReadonlyArray<String> => "causeTypes", "Option::is_none";
        readonly stack: String => "stack", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[JsonObject], [JsonValue]] from "../primitives/json.ts");
        link(type_only [[CorrelationContext]] from "./context.ts");
        item(ObservationPriority);
        item(ObservationPhase);
        item(OperationStatus);
        item(ObservationResourceInput);
        item(ObservationResource);
        item(ObservationEventName);
        item(ObservationEvent<Parameter<symbols::Name2>, Parameter<symbols::Data>>);
        item(SafeErrorRecord);
    }
}
