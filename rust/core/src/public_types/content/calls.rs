use super::*;

record! {
    #[doc = "A tool invocation requested by the model."]
    exported named data ToolCallBlock {
        mutable r#type: ToolCallBlockType => "type";
        #[doc = "Provider-issued call id; correlates with the matching tool result."]
        mutable id: ToolCallId => "id";
        mutable name: String => "name";
        #[doc = "Arguments as the RAW JSON string the model produced."]
        #[doc = ""]
        #[doc = "Deliberately not parsed here. Models emit invalid JSON often enough that"]
        #[doc = "parsing at the transport boundary would turn a recoverable \"tell the model it"]
        #[doc = "sent bad arguments\" into an unrecoverable stream failure. The tool layer"]
        #[doc = "parses, and reports any error back into the conversation."]
        mutable arguments: String => "arguments";
    }
}

literals! {
    internal inline ToolResultBlockType {
        ToolResult => "tool-result",
    }
}

record! {
    #[doc = "The result of a tool invocation, sent back to the model."]
    exported named data ToolResultBlock {
        mutable r#type: ToolResultBlockType => "type";
        mutable tool_call_id: ToolCallId => "toolCallId";
        mutable content: Vec<ContentBlock> => "content";
        mutable is_error: bool => "isError", "Option::is_none";
    }
}

data_catalog! {
    #[doc = "Merge-extensible content blocks keyed by `type`. Widen by declaration merging"]
    #[doc = "this interface; a new CORE block must land with support in every adapter."]
    map ContentBlockMap;
    #[doc = "The block `type` tag vocabulary; widens with {@link ContentBlockMap}."]
    keys ContentBlockType = ContentKind;
    #[doc = "Any known content block. Switch on `type` and fall through unknowns."]
    union ContentBlock;

    Text(text: TextBlock) => "text",
    Reasoning(reasoning: ReasoningBlock) => "reasoning",
    Image(image: ImageBlock) => "image",
    Document(document: DocumentBlock) => "document",
    NativeToolCall(native_tool_call: NativeToolCallBlock) => "native-tool-call",
    ToolCall(tool_call: ToolCallBlock) => "tool-call",
    ToolResult(tool_result: ToolResultBlock) => "tool-result",
}
