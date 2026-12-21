publish_schema! {
    emit {
        comment("The conversation model: content blocks, messages, and content projection.");
        link(type_export [[ContentBlock], [ContentBlockMap], [ContentBlockType], [AssistantTextPhase],
            [ReasoningKind], [DocumentBlock], [DocumentMediaType], [DocumentSource], [ImageBlock],
            [ImageDetail], [ImageMediaType], [ImageSource], [NativeToolCallBlock], [ReasoningBlock],
            [TextBlock], [TextAnnotation], [TextAnnotationMap], [ToolCallBlock], [ToolResultBlock],
            [UrlCitationAnnotation]] from "./content.ts");
        section();
        binding([type AssistantMessage] ",");
        binding([type AssistantProvenance] ",");
        binding([type A2AMessageSource] ",");
        binding([type AgentMessageSource] ",");
        binding([type Message] ",");
        binding([type MessageSource] ",");
        binding([type MessageSourceMap] ",");
        binding([type ModelMessageSource] ",");
        binding([type ToolMessageSource] ",");
        binding([type ToolResultMessage] ",");
        binding([type ToolResultMessageInput] ",");
        binding([type UserMessage] ",");
    }
}
