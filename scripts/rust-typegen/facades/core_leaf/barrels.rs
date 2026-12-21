use super::super::{
    Binding::{Type, Value},
    Module, link,
};

macro_rules! barrel {
    ($name:ident { $($path:literal => [$($binding:expr),* $(,)?];)* }) => {
        pub fn $name(module: &mut Module) {
            $(link(module, true, &[$($binding),*], $path);)*
        }
    };
}

barrel! { primitives {
    "./brand.ts" => [
        Value("MessageId"),
        Value("ProviderRequestId"),
        Value("ReasoningEffortId"),
        Value("ToolCallId"),
        Type("Branded"),
    ];
    "./freeze.ts" => [
        Value("deepFreeze"),
    ];
    "./json.ts" => [
        Value("isJsonValue"),
        Type("JsonObject"),
        Type("JsonValue"),
    ];
    "./never.ts" => [
        Value("assertNever"),
    ];
    "./snapshot.ts" => [
        Value("detachedFrozen"),
    ];
    "./version.ts" => [
        Value("SDK_VERSION"),
    ];
} }

barrel! { errors {
    "./agent-sdk-error.ts" => [
        Value("AgentSdkError"),
        Value("CONTEXT_WINDOW_EXCEEDED_CODE"),
        Value("EMPTY_RESPONSE_CODE"),
        Value("INVALID_CREDENTIAL_CODE"),
        Value("MISSING_CREDENTIAL_CODE"),
        Value("QUOTA_EXCEEDED_CODE"),
        Value("errorChain"),
        Value("isAgentSdkError"),
        Value("isContextWindowExceededError"),
        Value("isQuotaExceededError"),
    ];
    "./failure.ts" => [
        Value("normalizeModelFailure"),
        Type("ModelFailure"),
    ];
    "./model-error.ts" => [
        Value("MODEL_ERROR_CODES"),
        Value("ModelError"),
        Value("REGISTRY_ERROR_CODES"),
        Type("ModelErrorOptions"),
    ];
} }

barrel! { message {
    "./content.ts" => [
        Type("ContentBlock"),
        Type("ContentBlockMap"),
        Type("ContentBlockType"),
        Type("AssistantTextPhase"),
        Type("ReasoningKind"),
        Type("DocumentBlock"),
        Type("DocumentMediaType"),
        Type("DocumentSource"),
        Type("ImageBlock"),
        Type("ImageDetail"),
        Type("ImageMediaType"),
        Type("ImageSource"),
        Type("NativeToolCallBlock"),
        Type("ReasoningBlock"),
        Type("TextBlock"),
        Type("TextAnnotation"),
        Type("TextAnnotationMap"),
        Type("ToolCallBlock"),
        Type("ToolResultBlock"),
        Type("UrlCitationAnnotation"),
    ];
    "./message.ts" => [
        Value("createAssistantMessage"),
        Value("createMessage"),
        Value("createTextMessage"),
        Value("createToolResultMessage"),
        Value("createUserMessage"),
        Value("freezeMessage"),
        Type("AssistantMessage"),
        Type("AssistantProvenance"),
        Type("A2AMessageSource"),
        Type("AgentMessageSource"),
        Type("Message"),
        Type("MessageSource"),
        Type("MessageSourceMap"),
        Type("ModelMessageSource"),
        Type("ToolMessageSource"),
        Type("ToolResultMessage"),
        Type("ToolResultMessageInput"),
        Type("UserMessage"),
    ];
    "./projection.ts" => [
        Value("contentHasDocument"),
        Value("contentHasImage"),
        Value("projectDocumentsForTextModel"),
        Value("projectImagesForTextModel"),
        Value("textOnlyDocumentText"),
        Value("textOnlyImageText"),
    ];
} }

barrel! { stream {
    "./abort-race.ts" => [
        Value("AbortRace"),
    ];
    "./assembler.ts" => [
        Value("BlockAssembler"),
    ];
    "./text-accumulator.ts" => [
        Value("TextAccumulator"),
    ];
    "./chunk.ts" => [
        Type("FinishReason"),
        Type("FinishReasonMap"),
        Type("ReplayEnvelope"),
        Type("StreamChunk"),
        Type("TokenUsage"),
    ];
    "./idle-timeout.ts" => [
        Value("withIdleTimeout"),
    ];
    "./idle-timer.ts" => [
        Value("IdleTimer"),
        Value("MAX_TIMER_MS"),
    ];
} }

barrel! { contract {
    "./adapter.ts" => [
        Value("ModelAdapter"),
        Type("PreparedAdapterCall"),
    ];
    "./call-config.ts" => [
        Value("callConfigEquals"),
        Type("CallConfig"),
        Type("CallConfigAdapterDefaults"),
    ];
    "./generate-options.ts" => [
        Type("GenerateOptions"),
    ];
    "./output-format.ts" => [
        Type("JsonSchemaOutputFormat"),
        Type("ModelOutputFormat"),
        Type("TextOutputFormat"),
    ];
    "./model-info.ts" => [
        Type("ModelContext"),
        Type("ModelCatalogOptions"),
        Type("ModelCatalogSnapshot"),
        Type("ModelCatalogState"),
        Type("ModelInfo"),
        Type("ModelModality"),
        Type("ModelModalityMap"),
        Type("ModelReasoningInfo"),
        Type("ProviderInfo"),
        Type("ReasoningEffortInfo"),
        Type("ResolvedModelInfo"),
        Type("RuntimeDefaults"),
    ];
    "./retry-policy.ts" => [
        Value("MAX_TIMER_DELAY_MS"),
        Value("backoffDelayMs"),
        Value("isRetryable"),
        Value("resolveRetryPolicy"),
        Type("AlwaysRetryPolicyConfig"),
        Type("BackoffConfig"),
        Type("NormalRetryPolicyConfig"),
        Type("ResolvedAlwaysRetryPolicy"),
        Type("ResolvedNormalRetryPolicy"),
        Type("ResolvedRetryBackoff"),
        Type("ResolvedRetryPolicy"),
        Type("RetryPolicyConfig"),
    ];
    "./tool.ts" => [
        Value("isNativeToolSchema"),
        Type("ModelToolSchema"),
        Type("NativeImageGenerationTool"),
        Type("NativeToolName"),
        Type("NativeToolSchema"),
        Type("NativeToolSchemaMap"),
        Type("NativeWebSearchTool"),
        Type("ToolChoice"),
        Type("ToolSchema"),
        Type("WebSearchContentType"),
        Type("WebSearchLocation"),
    ];
} }

#[path = "barrels_public.rs"]
mod public;

pub(super) use public::*;
