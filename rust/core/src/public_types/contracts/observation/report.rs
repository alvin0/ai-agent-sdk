//! Core contract schema for `observation/report.ts`.

use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::contracts::observation::context::ObservationRunScope;
use crate::public_types::contracts::observation::context::SpanId;
use crate::public_types::contracts::observation::context::TraceId;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::contracts::observation::port::ObservationDeliverySummary;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::usage::AttemptUsageReport;
use crate::public_types::contracts::observation::usage::DispatchState;
use crate::public_types::contracts::observation::usage::UsageCounters;
use crate::public_types::contracts::observation::usage::UsageCoverage;
use crate::public_types::contracts::stream::chunk::StreamChunk;
use crate::public_types::*;

record! {
    exported named data ModelCallReport {
        readonly run_id: String => "runId";
        readonly trace_id: TraceId => "traceId";
        readonly model_call_id: String => "modelCallId";
        readonly span_id: SpanId => "spanId";
        readonly provider: String => "provider";
        #[doc = "Provider family independently of the selected route, when installed as a plugin."]
        readonly provider_family: String => "providerFamily", "Option::is_none";
        #[doc = "Exact plugin installation that owned the selected route."]
        readonly provider_plugin_id: String => "providerPluginId", "Option::is_none";
        readonly model: String => "model";
        readonly status: OperationStatus => "status";
        readonly started_at: String => "startedAt";
        readonly ended_at: String => "endedAt";
        readonly duration_ms: f64 => "durationMs";
        #[doc = "Milliseconds from this call's start until its first output chunk reached the"]
        #[doc = "caller (time to first output), including any failed attempts before it."]
        #[doc = "Omitted when the call produced no output."]
        readonly first_output_ms: f64 => "firstOutputMs", "Option::is_none";
        readonly finish_reason: String => "finishReason", "Option::is_none";
        #[doc = "Logical dispatch state, retained even when an adapter did not expose physical attempts."]
        readonly dispatch_state: DispatchState => "dispatchState", "Option::is_none";
        readonly coverage: UsageCoverage => "coverage";
        readonly reported: UsageCounters => "reported";
        readonly estimated: UsageCounters => "estimated", "Option::is_none";
        readonly attempts: ReadonlyArray<AttemptUsageReport> => "attempts";
        readonly possibly_billed_attempts_without_usage: f64 => "possiblyBilledAttemptsWithoutUsage";
        readonly authoritative: bool => "authoritative";
        readonly delivery: ObservationDeliverySummary => "delivery";
        readonly error: SafeErrorRecord => "error", "Option::is_none";
    }
}

record! {
    exported named host ModelCallHandle extends [AsyncIterable<StreamChunk>] flatten [base:
        AsyncIterable<StreamChunk>] {
        readonly run_id: String => "runId";
        readonly model_call_id: String => "modelCallId";
        readonly report: Promise<ModelCallReport> => "report";
    }
}

record! {
    #[doc = "Safe facts known immediately before one physical provider dispatch."]
    exported named data StartProviderAttemptInput {
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly method: String => "method";
        #[doc = "Scheme, host, and explicit non-default port only; never a path or query."]
        readonly origin: String => "origin";
    }
}

record! {
    #[doc = "Terminal facts supplied by a transport after exactly one dispatch boundary."]
    exported named data EndProviderAttemptInput {
        readonly status: OperationStatus => "status";
        readonly dispatch_state: DispatchState => "dispatchState";
        readonly reported: UsageCounters => "reported", "Option::is_none";
        #[doc = "False for a provisional snapshot, even when every counter is present."]
        readonly usage_final: bool => "usageFinal", "Option::is_none";
        readonly http_status: f64 => "httpStatus", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        #[doc = "Must already be safe for support reports; raw response bodies are forbidden."]
        readonly error: SafeErrorRecord => "error", "Option::is_none";
    }
}

record! {
    #[doc = "Safe scheduling facts between two physical provider attempts."]
    exported named data ProviderRetryScheduledInput {
        readonly next_attempt_number: f64 => "nextAttemptNumber";
        readonly delay_ms: f64 => "delayMs";
        readonly failure_code: String => "failureCode";
    }
}

record! {
    #[doc = "One physical provider-attempt lifecycle owned by the model-call handle."]
    exported named host ProviderAttemptHandle {
        readonly attempt_id: String => "attemptId";
        readonly attempt_number: f64 => "attemptNumber";
        readonly traceparent: String => "traceparent";
        method end: JsFn<(Arg<symbols::Input, EndProviderAttemptInput>,), AttemptUsageReport> => "end";
    }
}

record! {
    internal inline data ModelInvocationContextProviderOptionsShape {
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
    }
}

literals! {
    internal inline ModelInvocationContextTerminalCheckpointOwnerValue {
        ModelCall => "model-call",
        AgentRun => "agent-run",
    }
}

record! {
    exported named host ModelInvocationContext {
        readonly observation: ObservationPort => "observation", "Option::is_none";
        #[doc = "Safe SDK/service/runtime identity copied onto nested provider operations."]
        readonly resource: ObservationResource => "resource", "Option::is_none";
        #[doc = "Stable code-owned agent identity (`AgentDefinition.id`), when this call belongs to one."]
        readonly agent_id: String => "agentId", "Option::is_none";
        #[doc = "Extra headers/body fields for this agent's provider requests"]
        #[doc = "(`AgentDefinitionInput.providerOptions`), when this call belongs to an"]
        #[doc = "agent that configured one."]
        readonly provider_options: ModelInvocationContextProviderOptionsShape => "providerOptions", "Option::is_none";
        readonly correlation: Partial<CorrelationContext> => "correlation", "Option::is_none";
        readonly terminal_checkpoint_owner: ModelInvocationContextTerminalCheckpointOwnerValue =>
            "terminalCheckpointOwner", "Option::is_none";
        #[doc = "Shared sequence/monotonic scope when this call belongs to a larger agent run."]
        readonly scope: ObservationRunScope => "scope", "Option::is_none";
        #[doc = "Always present on AgentRuntime calls; optional for preserved low-level callers."]
        readonly logger: SdkLogger => "logger", "Option::is_none";
        #[doc = "Declares that the adapter will report the real network boundary itself."]
        readonly declare_provider_attempt_accounting: JsFn<(), Void> => "declareProviderAttemptAccounting",
            "Option::is_none";
        #[doc = "Internal transport accounting boundary. HTTP providers call this immediately"]
        #[doc = "before dispatch; audit mode may reject before any network request is invoked."]
        readonly start_provider_attempt: JsFn<(Arg<symbols::Input, StartProviderAttemptInput>,
            OptArg<symbols::Signal, AbortSignal>,), Promise<ProviderAttemptHandle>> =>
            "startProviderAttempt", "Option::is_none";
        readonly record_provider_retry: JsFn<(Arg<symbols::Input, ProviderRetryScheduledInput>,), Void> =>
            "recordProviderRetry", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[StreamChunk]] from "../stream/chunk.ts");
        section();
        link(type_only [[CorrelationContext], [ObservationRunScope], [SpanId], [TraceId]] from "./context.ts");
        link(type_only [[ObservationResource], [OperationStatus], [SafeErrorRecord]] from "./event.ts");
        link(type_only [[ObservationDeliverySummary], [ObservationPort]] from "./port.ts");
        link(type_only [[AttemptUsageReport], [DispatchState], [UsageCounters], [UsageCoverage]] from "./usage.ts");
        link(type_only [[SdkLogger]] from "../logging/types.ts");
        item(ModelCallReport);
        item(ModelCallHandle);
        item(StartProviderAttemptInput);
        item(EndProviderAttemptInput);
        item(ProviderRetryScheduledInput);
        item(ProviderAttemptHandle);
        item(ModelInvocationContext);
    }
}
