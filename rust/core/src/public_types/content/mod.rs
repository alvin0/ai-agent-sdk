use super::*;

mod blocks;
pub use blocks::*;
mod calls;
pub use calls::*;

publish! {
    emit_content
    #[doc = "Content blocks: the provider-neutral pieces a message is made of."]
    #[doc = ""]
    #[doc = "The union is merge-extensible — derived from {@link ContentBlockMap}, so a"]
    #[doc = "third-party adapter can widen it by declaration merging without forking the"]
    #[doc = "core. The consequence for consumers is a rule, not a suggestion: switch on"]
    #[doc = "`type` and FALL THROUGH unknown values, because a block you have never seen is"]
    #[doc = "a valid thing to receive."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/core/message/content"]
    imports [
        type_only [[ToolCallId]]
            from "../primitives/brand.ts";
        type_only [[JsonValue]]
            from "../primitives/json.ts";
    ]
    items [
        AssistantTextPhase,
        ReasoningKind,
        TextBlock,
        UrlCitationAnnotation,
        TextAnnotationMap,
        TextAnnotation,
        ReasoningBlock,
        ImageMediaType,
        ImageSource,
        ImageDetail,
        ImageBlock,
        DocumentMediaType,
        DocumentSource,
        DocumentBlock,
        NativeToolCallBlock,
        ToolCallBlock,
        ToolResultBlock,
        ContentBlockMap,
        ContentBlockType,
        ContentBlock,
    ]
}
