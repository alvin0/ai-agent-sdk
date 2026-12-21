use super::*;

literals! {
    #[doc = "Detail level requested for an input image."]
    exported named WireImageDetail {
        Auto => "auto",
        Low => "low",
        High => "high",
        Original => "original",
    }
}

literals! {
    internal inline WireContentPartInputTextType {
        InputText => "input_text",
    }
}

record! {
    internal inline data WireContentPartInputText {
        mutable r#type: WireContentPartInputTextType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireContentPartInputImageByUrlType {
        InputImageByUrl => "input_image",
    }
}

record! {
    internal inline data WireContentPartInputImageByUrl {
        mutable r#type: WireContentPartInputImageByUrlType => "type";
        mutable image_url: String => "image_url";
        mutable detail: WireImageDetail => "detail", "Option::is_none";
    }
}

literals! {
    internal inline WireContentPartInputImageByFileIdType {
        InputImageByUrl => "input_image",
    }
}

record! {
    internal inline data WireContentPartInputImageByFileId {
        mutable r#type: WireContentPartInputImageByFileIdType => "type";
        mutable file_id: String => "file_id";
        mutable detail: WireImageDetail => "detail", "Option::is_none";
    }
}

literals! {
    internal inline WireContentPartInputFileInlineType {
        InputFileInline => "input_file",
    }
}

record! {
    #[doc = "An inline file. `file_data` is a DATA URL, and `filename` is what the API"]
    #[doc = "reads the type from, so both travel together."]
    internal inline data WireContentPartInputFileInline {
        mutable r#type: WireContentPartInputFileInlineType => "type";
        mutable filename: String => "filename";
        mutable file_data: String => "file_data";
    }
}

type_docs! {
    WireContentPartInputFileDocs,
    "An inline file. `file_data` is a DATA URL, and `filename` is what the API",
    "reads the type from, so both travel together.",
}

literals! {
    internal inline WireContentPartInputFileByIdType {
        InputFileInline => "input_file",
    }
}

record! {
    internal inline data WireContentPartInputFileById {
        mutable r#type: WireContentPartInputFileByIdType => "type";
        mutable file_id: String => "file_id";
    }
}

literals! {
    internal inline WireContentPartInputFileByUrlType {
        InputFileInline => "input_file",
    }
}

record! {
    internal inline data WireContentPartInputFileByUrl {
        mutable r#type: WireContentPartInputFileByUrlType => "type";
        mutable file_url: String => "file_url";
    }
}

literals! {
    internal inline WireContentPartOutputTextType {
        OutputText => "output_text",
    }
}

record! {
    internal inline data WireContentPartOutputText {
        mutable r#type: WireContentPartOutputTextType => "type";
        mutable text: String => "text";
        mutable annotations: Vec<WireTextAnnotation> => "annotations", "Option::is_none";
    }
}

union! {
    #[doc = "One part of a message item's content."]
    exported named data WireContentPart as
        Either<
            WireContentPartInputText,
            Either<
                WireContentPartInputImageByUrl,
                Either<
                    WireContentPartInputImageByFileId,
                    Either<
                        Documented<WireContentPartInputFileDocs, WireContentPartInputFileInline>,
                        Either<
                            WireContentPartInputFileById,
                            Either<WireContentPartInputFileByUrl, WireContentPartOutputText>,
                        >,
                    >,
                >,
            >,
        > {
        InputText(WireContentPartInputText),
        InputImageByUrl(WireContentPartInputImageByUrl),
        InputImageByFileId(WireContentPartInputImageByFileId),
        InputFileInline(WireContentPartInputFileInline),
        InputFileById(WireContentPartInputFileById),
        InputFileByUrl(WireContentPartInputFileByUrl),
        OutputText(WireContentPartOutputText),
    }
}

literals! {
    internal inline WireTextAnnotationType {
        UrlCitation => "url_citation",
    }
}

record! {
    exported named data WireTextAnnotation {
        mutable r#type: WireTextAnnotationType => "type";
        mutable url: String => "url";
        mutable title: String => "title", "Option::is_none";
        mutable start_index: f64 => "start_index", "Option::is_none";
        mutable end_index: f64 => "end_index", "Option::is_none";
    }
}

literals! {
    internal inline WireReasoningSummaryType {
        SummaryText => "summary_text",
    }
}

record! {
    #[doc = "One summary paragraph of a reasoning item."]
    exported named data WireReasoningSummary {
        mutable r#type: WireReasoningSummaryType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireReasoningContentType {
        ReasoningText => "reasoning_text",
    }
}

record! {
    #[doc = "One body paragraph of a reasoning item."]
    exported named data WireReasoningContent {
        mutable r#type: WireReasoningContentType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireInputItemMessageType {
        Message => "message",
    }
}

literals! {
    internal inline WireInputItemMessageRole {
        User => "user",
        Assistant => "assistant",
        Developer => "developer",
        System => "system",
    }
}

literals! {
    internal inline WireInputItemMessagePhase {
        Commentary => "commentary",
        FinalAnswer => "final_answer",
    }
}

record! {
    internal inline data WireInputItemMessage {
        mutable r#type: WireInputItemMessageType => "type";
        mutable role: WireInputItemMessageRole => "role";
        mutable content: Vec<WireContentPart> => "content";
        mutable phase: WireInputItemMessagePhase => "phase", "Option::is_none";
    }
}

literals! {
    internal inline WireInputItemFunctionCallType {
        FunctionCall => "function_call",
    }
}

record! {
    internal inline data WireInputItemFunctionCall {
        mutable r#type: WireInputItemFunctionCallType => "type";
        #[doc = "Correlates with the matching output item."]
        mutable call_id: String => "call_id";
        mutable name: String => "name";
        #[doc = "JSON-encoded STRING, not an object."]
        mutable arguments: String => "arguments";
        #[doc = "Server-assigned item id, echoed back when known."]
        mutable id: String => "id", "Option::is_none";
    }
}

literals! {
    internal inline WireInputItemFunctionCallOutputType {
        FunctionCallOutput => "function_call_output",
    }
}

record! {
    internal inline data WireInputItemFunctionCallOutput {
        mutable r#type: WireInputItemFunctionCallOutputType => "type";
        mutable call_id: String => "call_id";
        #[doc = "Either plain text or structured content items."]
        mutable output: Either<String, Vec<WireContentPart>> => "output";
    }
}

literals! {
    internal inline WireInputItemReasoningType {
        Reasoning => "reasoning",
    }
}

record! {
    internal inline data WireInputItemReasoning {
        mutable r#type: WireInputItemReasoningType => "type";
        mutable id: String => "id", "Option::is_none";
        mutable summary: Vec<WireReasoningSummary> => "summary";
        mutable content: Vec<WireReasoningContent> => "content", "Option::is_none";
        #[doc = "Opaque encrypted reasoning, returned when `include` requests it."]
        #[doc = ""]
        #[doc = "Echoing it back is what lets the model keep its chain of thought across a"]
        #[doc = "tool-use loop; dropping it silently degrades multi-step quality."]
        mutable encrypted_content: Either<String, Null> => "encrypted_content", "Option::is_none";
    }
}

literals! {
    internal inline WireInputItemWebSearchCallType {
        WebSearchCall => "web_search_call",
    }
}

record! {
    internal inline data WireInputItemWebSearchCall {
        #[doc = "Provider-native web-search item replayed on a later request."]
        mutable r#type: WireInputItemWebSearchCallType => "type";
        mutable id: String => "id", "Option::is_none";
        mutable status: String => "status", "Option::is_none";
        mutable action: Unknown => "action", "Option::is_none";
    }
}

literals! {
    internal inline WireInputItemImageGenerationCallType {
        ImageGenerationCall => "image_generation_call",
    }
}

record! {
    internal inline data WireInputItemImageGenerationCall {
        #[doc = "Provider-native image-generation item replayed on a later request."]
        mutable r#type: WireInputItemImageGenerationCallType => "type";
        mutable id: String => "id", "Option::is_none";
        mutable status: String => "status", "Option::is_none";
        mutable result: Either<String, Null> => "result", "Option::is_none";
    }
}

union! {
    #[doc = "An item in the `input` array."]
    #[doc = ""]
    #[doc = "Note the shape of the conversation here: this is a FLAT list of items, not a"]
    #[doc = "list of messages with nested content. A tool result is its own top-level"]
    #[doc = "`function_call_output` item rather than a part inside a user message, and one"]
    #[doc = "assistant turn that reasoned, spoke, and called two tools becomes four items."]
    #[doc = "That is the main thing serialization has to get right."]
    exported named data WireInputItem {
        Message(WireInputItemMessage),
        FunctionCall(WireInputItemFunctionCall),
        FunctionCallOutput(WireInputItemFunctionCallOutput),
        Reasoning(WireInputItemReasoning),
        WebSearchCall(WireInputItemWebSearchCall),
        ImageGenerationCall(WireInputItemImageGenerationCall),
    }
}

literals! {
    internal inline WireFunctionToolType {
        Function => "function",
    }
}

record! {
    #[doc = "A function tool, flat rather than nested under a `function` key."]
    exported named data WireFunctionTool {
        mutable r#type: WireFunctionToolType => "type";
        mutable name: String => "name";
        mutable description: String => "description";
        mutable strict: bool => "strict";
        mutable parameters: Record<String, Unknown> => "parameters";
    }
}

record! {
    exported named data WireNativeTool
        index [entries: IndexField<symbols::Key, String, Unknown> => index] {
        mutable r#type: String => "type";
    }
}

union! {
    exported named data WireTool {
        WireFunctionTool(WireFunctionTool),
        WireNativeTool(WireNativeTool),
    }
}

literals! {
    internal inline WireToolChoiceAuto {
        Auto => "auto",
    }
}
