use super::*;

literals! {
    internal inline WireImageSourceBase64Type {
        Base64 => "base64",
    }
}

record! {
    internal inline data WireImageSourceBase64 {
        mutable r#type: WireImageSourceBase64Type => "type";
        mutable media_type: String => "media_type";
        mutable data: String => "data";
    }
}

literals! {
    internal inline WireImageSourceUrlType {
        Url => "url",
    }
}

record! {
    internal inline data WireImageSourceUrl {
        mutable r#type: WireImageSourceUrlType => "type";
        mutable url: String => "url";
    }
}

union! {
    #[doc = "Image bytes as the Messages API accepts them."]
    exported named data WireImageSource {
        Base64(WireImageSourceBase64),
        Url(WireImageSourceUrl),
    }
}

literals! {
    internal inline WireDocumentSourceBase64Type {
        Base64 => "base64",
    }
}

record! {
    internal inline data WireDocumentSourceBase64 {
        mutable r#type: WireDocumentSourceBase64Type => "type";
        mutable media_type: String => "media_type";
        mutable data: String => "data";
    }
}

literals! {
    internal inline WireDocumentSourceUrlType {
        Url => "url",
    }
}

record! {
    internal inline data WireDocumentSourceUrl {
        mutable r#type: WireDocumentSourceUrlType => "type";
        mutable url: String => "url";
    }
}

literals! {
    internal inline WireDocumentSourceFileType {
        File => "file",
    }
}

record! {
    internal inline data WireDocumentSourceFile {
        mutable r#type: WireDocumentSourceFileType => "type";
        mutable file_id: String => "file_id";
    }
}

union! {
    #[doc = "Document bytes as the Messages API accepts them."]
    #[doc = ""]
    #[doc = "Unlike {@link WireImageSource}, this one DOES accept a Files API id, which is"]
    #[doc = "the recommended path for a PDF large enough to strain the 32 MB request cap."]
    exported named data WireDocumentSource {
        Base64(WireDocumentSourceBase64),
        Url(WireDocumentSourceUrl),
        File(WireDocumentSourceFile),
    }
}

literals! {
    internal inline WireCacheControlType {
        Ephemeral => "ephemeral",
    }
}

literals! {
    internal inline WireCacheControlTtl {
        Value5m => "5m",
        Value1h => "1h",
    }
}

record! {
    #[doc = "A cache breakpoint. Marks \"everything up through this block\" as worth"]
    #[doc = "keeping warm — this API charges a premium to WRITE the cache once and a"]
    #[doc = "steep discount to READ it on every later request that repeats the same"]
    #[doc = "prefix verbatim, which is exactly what a multi-turn conversation does."]
    exported named data WireCacheControl {
        mutable r#type: WireCacheControlType => "type";
        #[doc = "Defaults to this API's own default (5 minutes) when omitted."]
        mutable ttl: WireCacheControlTtl => "ttl", "Option::is_none";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1TextType {
        Text => "text",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1Text {
        mutable r#type: WireRequestBlockShapePart1TextType => "type";
        mutable text: String => "text";
        mutable citations: Vec<WireCitation> => "citations", "Option::is_none";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1ImageType {
        Image => "image",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1Image {
        mutable r#type: WireRequestBlockShapePart1ImageType => "type";
        mutable source: WireImageSource => "source";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1DocumentType {
        Document => "document",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1DocumentCitations {
        mutable enabled: bool => "enabled";
    }
}

record! {
    internal inline data WireRequestBlockShapePart1Document {
        mutable r#type: WireRequestBlockShapePart1DocumentType => "type";
        mutable source: WireDocumentSource => "source";
        mutable title: String => "title", "Option::is_none";
        mutable context: String => "context", "Option::is_none";
        mutable citations: WireRequestBlockShapePart1DocumentCitations => "citations", "Option::is_none";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1ToolUseType {
        ToolUse => "tool_use",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1ToolUse {
        mutable r#type: WireRequestBlockShapePart1ToolUseType => "type";
        mutable id: String => "id";
        mutable name: String => "name";
        mutable input: Unknown => "input";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1ToolResultType {
        ToolResult => "tool_result",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1ToolResult {
        mutable r#type: WireRequestBlockShapePart1ToolResultType => "type";
        mutable tool_use_id: String => "tool_use_id";
        mutable content: Either<Vec<WireToolResultContent>, String> => "content";
        mutable is_error: bool => "is_error", "Option::is_none";
    }
}

literals! {
    internal inline WireRequestBlockShapePart1ThinkingType {
        Thinking => "thinking",
    }
}

record! {
    #[doc = "An echoed thinking block. `signature` is mandatory on the way back: the API"]
    #[doc = "verifies it to confirm the block is genuinely Claude's own reasoning."]
    internal inline data WireRequestBlockShapePart1Thinking {
        mutable r#type: WireRequestBlockShapePart1ThinkingType => "type";
        mutable thinking: String => "thinking";
        mutable signature: String => "signature";
    }
}

type_docs! {
    WireRequestBlockShapePart1ThinkingDocs,
    "An echoed thinking block. `signature` is mandatory on the way back: the API",
    "verifies it to confirm the block is genuinely Claude's own reasoning.",
}

literals! {
    internal inline WireRequestBlockShapePart1RedactedThinkingType {
        RedactedThinking => "redacted_thinking",
    }
}

record! {
    internal inline data WireRequestBlockShapePart1RedactedThinking {
        mutable r#type: WireRequestBlockShapePart1RedactedThinkingType => "type";
        mutable data: String => "data";
    }
}

union! {
    internal inline data WireRequestBlockShapePart1 as
        Either<
            WireRequestBlockShapePart1Text,
            Either<
                WireRequestBlockShapePart1Image,
                Either<
                    WireRequestBlockShapePart1Document,
                    Either<
                        WireRequestBlockShapePart1ToolUse,
                        Either<
                            WireRequestBlockShapePart1ToolResult,
                            Either<
                                Documented<
                                    WireRequestBlockShapePart1ThinkingDocs,
                                    WireRequestBlockShapePart1Thinking,
                                >,
                                Either<
                                    WireRequestBlockShapePart1RedactedThinking,
                                    Either<WireServerToolUseBlock, WireWebSearchToolResultBlock>,
                                >,
                            >,
                        >,
                    >,
                >,
            >,
        > {
        Text(WireRequestBlockShapePart1Text),
        Image(WireRequestBlockShapePart1Image),
        Document(WireRequestBlockShapePart1Document),
        ToolUse(WireRequestBlockShapePart1ToolUse),
        ToolResult(WireRequestBlockShapePart1ToolResult),
        Thinking(WireRequestBlockShapePart1Thinking),
        RedactedThinking(WireRequestBlockShapePart1RedactedThinking),
        WireServerToolUseBlock(WireServerToolUseBlock),
        WireWebSearchToolResultBlock(WireWebSearchToolResultBlock),
    }
}

record! {
    internal inline data WireRequestBlockShapePart2 {
        mutable cache_control: WireCacheControl => "cache_control", "Option::is_none";
    }
}

alias! {
    #[doc = "A request-side content block."]
    exported WireRequestBlock = And<Paren<WireRequestBlockShapePart1>, WireRequestBlockShapePart2>;
}

literals! {
    internal inline WireServerToolUseBlockType {
        ServerToolUse => "server_tool_use",
    }
}

record! {
    exported named data WireServerToolUseBlock {
        mutable r#type: WireServerToolUseBlockType => "type";
        mutable id: String => "id";
        mutable name: String => "name";
        mutable input: Unknown => "input";
    }
}

literals! {
    internal inline WireWebSearchToolResultBlockType {
        WebSearchToolResult => "web_search_tool_result",
    }
}

record! {
    exported named data WireWebSearchToolResultBlock {
        mutable r#type: WireWebSearchToolResultBlockType => "type";
        mutable tool_use_id: String => "tool_use_id";
        mutable content: Unknown => "content";
        mutable caller: Unknown => "caller", "Option::is_none";
    }
}

record! {
    exported named data WireCitation
        index [entries: IndexField<symbols::Key, String, Unknown> => index] {
        mutable r#type: String => "type";
    }
}

literals! {
    internal inline WireToolResultContentTextType {
        Text => "text",
    }
}

record! {
    internal inline data WireToolResultContentText {
        mutable r#type: WireToolResultContentTextType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireToolResultContentImageType {
        Image => "image",
    }
}

record! {
    internal inline data WireToolResultContentImage {
        mutable r#type: WireToolResultContentImageType => "type";
        mutable source: WireImageSource => "source";
    }
}

union! {
    #[doc = "What a `tool_result` block may carry back to the model."]
    exported named data WireToolResultContent {
        Text(WireToolResultContentText),
        Image(WireToolResultContentImage),
    }
}

literals! {
    internal inline WireMessageRole {
        User => "user",
        Assistant => "assistant",
    }
}
