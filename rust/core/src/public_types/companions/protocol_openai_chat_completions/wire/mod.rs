use super::super::super::*;

mod part_1;
pub use part_1::*;
mod part_2;
pub use part_2::*;

publish! {
    emit_0
    #[doc = "The OpenAI Chat Completions wire shapes and the dialect describing how one"]
    #[doc = "endpoint differs from another."]
    #[doc = ""]
    #[doc = "\"OpenAI-compatible\" is a family, not a single API: gateways, Azure"]
    #[doc = "deployments, editor-subscription endpoints, and self-hosted proxies all speak"]
    #[doc = "this protocol with small, well-known divergences — which field caps the"]
    #[doc = "output length, whether"]
    #[doc = "`parallel_tool_calls` is accepted at all, whether the system prompt travels"]
    #[doc = "as `system` or as `developer`. Those divergences are expressed here as DATA"]
    #[doc = "({@link ChatCompletionsDialect}) so the serializer and the translator stay"]
    #[doc = "single-implementation."]
    #[doc = ""]
    #[doc = "These types never leave this folder except through `ChatCompletionsDialect`."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/protocols/openai-chat-completions/wire"]
    imports []
    items [
        WireImageDetail,
        WireContentPart,
        WireToolCall,
        WireMessage,
        WireFunctionTool,
        WireTool,
        WireToolChoice,
        WireResponseFormat,
        WireStreamOptions,
        WireRequest,
        WirePromptTokensDetails,
        WireCompletionTokensDetails,
        WireUsage,
        WireFinishReason,
        WireToolCallDelta,
        WireChoiceDelta,
        WireStreamChoice,
        WireStreamChunk,
        WireChoice,
        WireResponse,
        WireErrorBody,
        WireErrorResponse,
        ChatCompletionsDialect,
    ]
}
