//! Core contract schema for `agent/loop/turn/types.ts`.

use crate::public_types::contracts::agent::accounting::contracts::RunAccountingPort;
use crate::public_types::contracts::agent::context::types::ContextSection;
use crate::public_types::contracts::agent::history::image_retention::ImageRetentionOptions;
use crate::public_types::contracts::agent::r#loop::event_types::AssistantContentTiming;
use crate::public_types::contracts::agent::r#loop::event_types::TurnEndReason;
use crate::public_types::contracts::agent::r#loop::event_types::TurnHooks;
use crate::public_types::contracts::agent::r#loop::types::TurnBounds;
use crate::public_types::contracts::agent::tool::approval::ApprovalBroker;
use crate::public_types::contracts::agent::tool::nested::ExperimentalProgramGrant;
use crate::public_types::contracts::agent::tool::output_budget::types::SpillStore;
use crate::public_types::contracts::agent::tool::pipeline_contract::ToolCallRequest;
use crate::public_types::contracts::agent::tool::pipeline_contract::ToolInterceptor;
use crate::public_types::contracts::agent::trace::types::TraceRef;
use crate::public_types::contracts::contract::tool::NativeToolSchema;
use crate::public_types::contracts::contract::tool::ToolChoice;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::contracts::observation::context::SpanId;
use crate::public_types::contracts::observation::context::TraceId;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::contracts::stream::chunk::FinishReason;
use crate::public_types::contracts::stream::chunk::TokenUsage;
use crate::public_types::*;
schema_ref!(host ImportedLifecycleScope => "LifecycleScope" from "../../../internal/rust-host/agent-hook-registry.ts");
schema_ref!(host ToolErrorRendering => "ToolErrorRendering");
schema_ref!(host ModelRegistry => "ModelRegistry");
schema_ref!(data CallConfig [CallConfig] => "CallConfig");
schema_ref!(host History => "History");
schema_ref!(host ToolCatalog => "ToolCatalog");
schema_ref!(data ModelOutputFormat [ModelOutputFormat] => "ModelOutputFormat");
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");

literals! {
    internal inline TurnFinalizePromptForcedReasonArgument2BudgetExhaustedKindValue {
        BudgetExhausted => "budget-exhausted",
    }
}

record! {
    internal inline data TurnFinalizePromptForcedReasonArgument2BudgetExhaustedShape {
        mutable kind: TurnFinalizePromptForcedReasonArgument2BudgetExhaustedKindValue => "kind";
    }
}

literals! {
    internal inline TurnFinalizePromptForcedReasonArgument2CompletedKindValue {
        Completed => "completed",
    }
}

record! {
    internal inline data TurnFinalizePromptForcedReasonArgument2CompletedShape {
        mutable kind: TurnFinalizePromptForcedReasonArgument2CompletedKindValue => "kind";
    }
}

union! {
    internal inline data TurnFinalizePromptForcedReasonArgument2Union {
        BudgetExhausted(Box<TurnFinalizePromptForcedReasonArgument2BudgetExhaustedShape>),
        Completed(Box<TurnFinalizePromptForcedReasonArgument2CompletedShape>),
    }
}

record! {
    internal inline data TurnFinalizePromptForcedShape {
        readonly text: String => "text";
        readonly reason: Extract<TurnEndReason, TurnFinalizePromptForcedReasonArgument2Union> => "reason";
    }
}

union! {
    internal inline data TurnFinalizePromptResultUnion {
        Message(Box<Message>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "How a mode confirms an answer its budget forced; see `RunTurnOptions.finalize`."]
    exported named host TurnFinalize {
        #[doc = "The only tools that may run in the window, budget-exempt or not."]
        readonly tools: ReadonlyArray<String> => "tools";
        #[doc = "The instruction that opens the window, given the forced answer; undefined"]
        #[doc = "ends the turn on that answer as before."]
        method prompt: JsFn<(Arg<symbols::Forced, TurnFinalizePromptForcedShape>,),
            TurnFinalizePromptResultUnion> => "prompt";
        #[doc = "Whether the window confirmed an answer. Only then may text written in the"]
        #[doc = "window replace the forced answer; a model that declines to confirm often"]
        #[doc = "writes a short note about what is missing, which must not erase the"]
        #[doc = "evidence-bearing answer it qualifies."]
        method confirmed: JsFn<(), bool> => "confirmed";
    }
}

literals! {
    internal inline RunTurnOptionsImagePolicyValue {
        Strict => "strict",
        Project => "project",
    }
}

literals! {
    internal inline RunTurnOptionsModelTimeoutMsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data RunTurnOptionsModelTimeoutMsUnion {
        Number(f64),
        Auto(RunTurnOptionsModelTimeoutMsAutoValue),
    }
}

union! {
    internal inline data RunTurnOptionsHookTimeoutMsUnion {
        Number(f64),
        Auto(RunTurnOptionsModelTimeoutMsAutoValue),
    }
}

literals! {
    internal inline RunTurnOptionsCommentaryValue {
        Auto => "auto",
        Concise => "concise",
        Off => "off",
    }
}

record! {
    internal inline data RunTurnOptionsTraceShape {
        readonly trace_id: TraceId => "traceId", "Option::is_none";
        readonly parent_span_id: SpanId => "parentSpanId", "Option::is_none";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly agent_id: String => "agentId", "Option::is_none";
        readonly agent_name: String => "agentName", "Option::is_none";
    }
}

record! {
    exported named host RunTurnOptions {
        #[doc = "@internal Inspect late steering before capturing the model request."]
        readonly lifecycle_scope: ImportedLifecycleScope => "lifecycleScope", "Option::is_none";
        #[doc = "Lets a mode confirm an answer the budget forced, for up to"]
        #[doc = "`bounds.finalizeSteps` more steps in which only `tools` run. The turn still"]
        #[doc = "ends with the budget reason that forced the answer, and keeps that answer"]
        #[doc = "unless the window produced a new one. Without it the turn ends on the"]
        #[doc = "forced answer."]
        readonly finalize: TurnFinalize => "finalize", "Option::is_none";
        readonly validate_output: JsFn<(Arg<symbols::Value, Unknown>,), Void> => "validateOutput", "Option::is_none";
        #[doc = "strict rejects known text-only models when request history contains images; project permits \
            lossy conversion."]
        readonly image_policy: RunTurnOptionsImagePolicyValue => "imagePolicy", "Option::is_none";
        #[doc = "Provider-neutral image count cap applied after hooks, to every model request."]
        readonly image_retention: ImageRetentionOptions => "imageRetention", "Option::is_none";
        #[doc = "Defaults to exposing stable tool error codes as `[CODE] message`."]
        readonly tool_error_rendering: ToolErrorRendering => "toolErrorRendering", "Option::is_none";
        #[doc = "strict rejects document refusal; project permits lossy conversion."]
        readonly document_policy: RunTurnOptionsImagePolicyValue => "documentPolicy", "Option::is_none";
        readonly registry: ModelRegistry => "registry";
        readonly config: CallConfig => "config";
        readonly history: History => "history";
        readonly tools: ToolCatalog => "tools", "Option::is_none";
        #[doc = "Tools executed inside the provider response (web search, image generation)."]
        readonly native_tools: ReadonlyArray<NativeToolSchema> => "nativeTools", "Option::is_none";
        #[doc = "Optional provider-neutral selection constraint for host or native tools."]
        readonly tool_choice: ToolChoice => "toolChoice", "Option::is_none";
        #[doc = "Visible response format applied only when the loop produces its final answer."]
        readonly output_format: ModelOutputFormat => "outputFormat", "Option::is_none";
        readonly system: String => "system", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        readonly bounds: Partial<TurnBounds> => "bounds", "Option::is_none";
        readonly hooks: TurnHooks => "hooks", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Runtime-bound correlation; optional for the preserved low-level runner."]
        readonly logger: SdkLogger => "logger", "Option::is_none";
        #[doc = "Maximum wait for an uncooperative producer after the event consumer stops. Defaults to 30s."]
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        #[doc = "Total model-call cap; omitted or 'auto' (default) means none."]
        readonly model_timeout_ms: RunTurnOptionsModelTimeoutMsUnion => "modelTimeoutMs", "Option::is_none";
        #[doc = "Longest silence between model stream chunks before the call is cut; defaults to 10 minutes."]
        readonly model_idle_timeout_ms: f64 => "modelIdleTimeoutMs", "Option::is_none";
        #[doc = "Maximum serialized request bytes passed to a model adapter. Defaults to 32 MiB."]
        readonly max_model_request_bytes: f64 => "maxModelRequestBytes", "Option::is_none";
        #[doc = "Maximum serialized response bytes accepted from one model stream. Defaults to 32 MiB."]
        readonly max_model_response_bytes: f64 => "maxModelResponseBytes", "Option::is_none";
        #[doc = "Maximum chunks accepted from one model stream. Defaults to 100,000."]
        readonly max_model_stream_events: f64 => "maxModelStreamEvents", "Option::is_none";
        #[doc = "Per-hook deadline; omitted or 'auto' (default) means none."]
        readonly hook_timeout_ms: RunTurnOptionsHookTimeoutMsUnion => "hookTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait after a timed-out hook ignores cancellation. Defaults to 30 seconds."]
        readonly hook_teardown_timeout_ms: f64 => "hookTeardownTimeoutMs", "Option::is_none";
        #[doc = "Ask the model for concise user-visible progress narration around tool use."]
        readonly commentary: RunTurnOptionsCommentaryValue => "commentary", "Option::is_none";
        readonly trace: RunTurnOptionsTraceShape => "trace", "Option::is_none";
        #[doc = "Internal canonical accounting surface supplied by AgentSession."]
        readonly accounting: RunAccountingPort => "accounting", "Option::is_none";
        #[doc = "Where oversized tool output is saved instead of being cut."]
        #[doc = ""]
        #[doc = "Mounting one switches the default `auto` policy from truncating to"]
        #[doc = "spilling, so nothing the model asked for is lost — it reads a preview and"]
        #[doc = "retrieves the rest."]
        readonly spill_store: SpillStore => "spillStore", "Option::is_none";
        #[doc = "Experimental: program tools and the tools each may call. Off by default."]
        #[doc = "Child calls spend this turn's tool budget and never enter model history."]
        readonly experimental_programs: ReadonlyArray<ExperimentalProgramGrant> => "experimentalPrograms",
            "Option::is_none";
        #[doc = "Model-visible context recomputed before every model round."]
        #[doc = ""]
        #[doc = "Each section owns one surface node and rewrites it only when its revision"]
        #[doc = "changes, so unchanged context costs nothing after the first write."]
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections", "Option::is_none";
    }
}

literals! {
    #[doc = "Internal request phase: structured process rounds defer the caller's final format."]
    exported named ModelRoundPhase {
        Standard => "standard",
        Process => "process",
        Final => "final",
        ForcedFinal => "forced-final",
    }
}

record! {
    exported named data RoundResult {
        readonly trace: TraceRef => "trace";
        readonly message: Message => "message", "Option::is_none";
        readonly finish: FinishReason => "finish";
        readonly usage: TokenUsage => "usage", "Option::is_none";
        readonly report: ModelCallReport => "report", "Option::is_none";
        readonly usage_required: bool => "usageRequired", "Option::is_none";
        readonly usage_unavailable: bool => "usageUnavailable", "Option::is_none";
        readonly calls: ReadonlyArray<ToolCallRequest> => "calls";
        #[doc = "Tool-call ids the provider repeated, which were dropped rather than run."]
        #[doc = ""]
        #[doc = "Two calls cannot share one id — a result pairs to exactly one — so the"]
        #[doc = "repeat goes and the first one stands. Reported so the model can be told"]
        #[doc = "what happened instead of silently receiving one result for two calls."]
        readonly dropped_duplicate_calls: ReadonlyArray<String> => "droppedDuplicateCalls", "Option::is_none";
        readonly after_tool_call_ids: ReadonlyArray<ToolCallId> => "afterToolCallIds";
        readonly timing: AssistantContentTiming => "timing";
    }
}

publish_schema! {
    emit_imports {
        link(type_only [[ExperimentalProgramGrant]] from "../../tool/nested.ts");
        link(type_only [[CallConfig]] from "../../../contract/index.ts");
        link(type_only [[ModelOutputFormat], [NativeToolSchema], [ToolChoice]] from "../../../contract/index.ts");
        link(mixed [[type Message]] from "../../../message/index.ts");
        link(type_only [[FinishReason], [TokenUsage]] from "../../../stream/index.ts");
        link(type_only [[ToolCallId]] from "../../../primitives/index.ts");
        link(type_only [[ModelRegistry]] from "../../../runtime/index.ts");
        link(type_only [[ModelCallReport]] from "../../../observation/index.ts");
        link(type_only [[RunAccountingPort]] from "../../accounting/contracts.ts");
    }
}

publish_schema! {
    emit_types {
        link(type_only [[ApprovalBroker]] from "../../tool/approval.ts");
        link(type_only [[ToolInterceptor], [ToolCallRequest]] from "../../tool/pipeline-contract.ts");
        link(type_only [[ToolCatalog]] from "../../tool/registry.ts");
        link(type_only [[SpillStore]] from "../../tool/output-budget.ts");
        link(type_only [[ContextSection]] from "../../context/types.ts");
        link(mixed [[type SpanId], [type TraceId], [type TraceRef]] from "../../trace/trace.ts");
        link(type_only [[AssistantContentTiming], [TurnBounds], [TurnEndReason], [TurnHooks]] from "../types.ts");
        link(type_only [[SdkLogger]] from "../../../logging/types.ts");
        link(type_only [[ImageRetentionOptions]] from "../../history/image-retention.ts");
        link(type_only [[ToolErrorRendering]] from "../../tool/errors.ts");
        item(TurnFinalize);
        item(RunTurnOptions);
        item(ModelRoundPhase);
        item(RoundResult);
    }
}
