use super::*;

literals! {
    internal inline GeminiInteractionsDialectThinkingSummaries {
        Auto => "auto",
        None => "none",
    }
}

record! {
    exported named data GeminiInteractionsDialect {
        #[doc = "Whether Google may retain the request and interaction. Defaults to false."]
        readonly store: bool => "store";
        #[doc = "Whether thought summaries should be requested when reasoning is selected."]
        readonly thinking_summaries: GeminiInteractionsDialectThinkingSummaries => "thinkingSummaries";
    }
}

literals! {
    internal inline WireTextContentType {
        Text => "text",
    }
}

record! {
    exported named data WireTextContent {
        mutable r#type: WireTextContentType => "type";
        mutable text: String => "text";
        mutable annotations: Vec<WireAnnotation> => "annotations", "Option::is_none";
    }
}

literals! {
    internal inline WireImageContentType {
        Image => "image",
    }
}

literals! {
    internal inline WireImageContentResolution {
        Low => "low",
        Medium => "medium",
        High => "high",
        UltraHigh => "ultra_high",
    }
}

record! {
    exported named data WireImageContent {
        mutable r#type: WireImageContentType => "type";
        mutable data: String => "data", "Option::is_none";
        mutable uri: String => "uri", "Option::is_none";
        mutable mime_type: String => "mime_type", "Option::is_none";
        mutable resolution: WireImageContentResolution => "resolution", "Option::is_none";
    }
}

literals! {
    internal inline WireDocumentContentType {
        Document => "document",
    }
}

record! {
    #[doc = "An inline or uploaded document, read with native vision rather than as text."]
    exported named data WireDocumentContent {
        mutable r#type: WireDocumentContentType => "type";
        mutable data: String => "data", "Option::is_none";
        mutable uri: String => "uri", "Option::is_none";
        mutable mime_type: String => "mime_type", "Option::is_none";
    }
}

union! {
    exported named data WireContent {
        WireTextContent(WireTextContent),
        WireImageContent(WireImageContent),
        WireDocumentContent(WireDocumentContent),
    }
}

literals! {
    internal inline WireStepUserInputType {
        UserInput => "user_input",
    }
}

record! {
    internal inline data WireStepUserInput {
        mutable r#type: WireStepUserInputType => "type";
        mutable content: Vec<WireContent> => "content";
    }
}

literals! {
    internal inline WireStepModelOutputType {
        ModelOutput => "model_output",
    }
}

record! {
    internal inline data WireStepModelOutput {
        mutable r#type: WireStepModelOutputType => "type";
        mutable content: Vec<WireContent> => "content";
    }
}

literals! {
    internal inline WireStepThoughtType {
        Thought => "thought",
    }
}

record! {
    internal inline data WireStepThought {
        mutable r#type: WireStepThoughtType => "type";
        mutable signature: String => "signature", "Option::is_none";
        mutable summary: Vec<WireContent> => "summary", "Option::is_none";
    }
}

literals! {
    internal inline WireStepFunctionCallType {
        FunctionCall => "function_call",
    }
}

record! {
    internal inline data WireStepFunctionCall {
        mutable r#type: WireStepFunctionCallType => "type";
        mutable id: String => "id";
        mutable name: String => "name";
        mutable arguments: Record<String, Unknown> => "arguments";
    }
}

literals! {
    internal inline WireStepFunctionResultType {
        FunctionResult => "function_result",
    }
}

union! {
    internal inline data WireStepFunctionResultResult {
        String(String),
        Record(Record<String, Unknown>),
        List(Vec<WireContent>),
    }
}

record! {
    internal inline data WireStepFunctionResult {
        mutable r#type: WireStepFunctionResultType => "type";
        mutable call_id: String => "call_id";
        mutable name: String => "name", "Option::is_none";
        mutable result: WireStepFunctionResultResult => "result";
        mutable is_error: bool => "is_error", "Option::is_none";
    }
}

union! {
    exported named data WireStep {
        UserInput(WireStepUserInput),
        ModelOutput(WireStepModelOutput),
        Thought(WireStepThought),
        FunctionCall(WireStepFunctionCall),
        FunctionResult(WireStepFunctionResult),
    }
}

literals! {
    internal inline WireFunctionToolType {
        Function => "function",
    }
}

record! {
    exported named data WireFunctionTool {
        mutable r#type: WireFunctionToolType => "type";
        mutable name: String => "name";
        mutable description: String => "description";
        mutable parameters: Readonly<Record<String, Unknown>> => "parameters";
    }
}

literals! {
    internal inline WireGoogleSearchToolType {
        GoogleSearch => "google_search",
    }
}

literals! {
    internal inline WireGoogleSearchToolSearchTypesItem1 {
        WebSearch => "web_search",
    }
}

record! {
    exported named data WireGoogleSearchTool {
        mutable r#type: WireGoogleSearchToolType => "type";
        mutable search_types: Tuple1<WireGoogleSearchToolSearchTypesItem1> => "search_types";
    }
}

union! {
    exported named data WireTool {
        WireFunctionTool(WireFunctionTool),
        WireGoogleSearchTool(WireGoogleSearchTool),
    }
}

literals! {
    internal inline WireToolChoiceAuto {
        Auto => "auto",
    }
}

literals! {
    internal inline WireToolChoiceAny {
        Any => "any",
    }
}

literals! {
    internal inline WireToolChoiceNone {
        None => "none",
    }
}

literals! {
    internal inline WireToolChoiceObjectAllowedToolsMode {
        Any => "any",
    }
}

record! {
    internal inline data WireToolChoiceObjectAllowedTools {
        mutable mode: WireToolChoiceObjectAllowedToolsMode => "mode";
        mutable tools: Vec<String> => "tools";
    }
}

record! {
    internal inline data WireToolChoiceObject {
        mutable allowed_tools: WireToolChoiceObjectAllowedTools => "allowed_tools";
    }
}

union! {
    exported named data WireToolChoice {
        Auto(WireToolChoiceAuto),
        Any(WireToolChoiceAny),
        None(WireToolChoiceNone),
        Object(WireToolChoiceObject),
    }
}

literals! {
    internal inline WireGenerationConfigThinkingSummaries {
        Auto => "auto",
        None => "none",
    }
}

record! {
    exported named data WireGenerationConfig {
        mutable max_output_tokens: f64 => "max_output_tokens", "Option::is_none";
        mutable temperature: f64 => "temperature", "Option::is_none";
        mutable top_p: f64 => "top_p", "Option::is_none";
        mutable stop_sequences: Vec<String> => "stop_sequences", "Option::is_none";
        mutable thinking_level: String => "thinking_level", "Option::is_none";
        mutable thinking_summaries: WireGenerationConfigThinkingSummaries => "thinking_summaries", "Option::is_none";
        mutable tool_choice: WireToolChoice => "tool_choice", "Option::is_none";
    }
}

literals! {
    internal inline WireResponseFormatTextType {
        Text => "text",
    }
}

literals! {
    internal inline WireResponseFormatTextMimeType {
        TextPlain => "text/plain",
    }
}

record! {
    internal inline data WireResponseFormatText {
        mutable r#type: WireResponseFormatTextType => "type";
        mutable mime_type: WireResponseFormatTextMimeType => "mime_type";
    }
}

literals! {
    internal inline WireResponseFormatJsonType {
        Text => "text",
    }
}

literals! {
    internal inline WireResponseFormatJsonMimeType {
        ApplicationJson => "application/json",
    }
}

record! {
    internal inline data WireResponseFormatJson {
        mutable r#type: WireResponseFormatJsonType => "type";
        mutable mime_type: WireResponseFormatJsonMimeType => "mime_type";
        mutable schema: Readonly<Record<String, Unknown>> => "schema";
    }
}

union! {
    exported named data WireResponseFormat {
        Text(WireResponseFormatText),
        Json(WireResponseFormatJson),
    }
}

record! {
    exported named data WireRequest {
        mutable model: String => "model";
        mutable input: Vec<WireStep> => "input";
        mutable system_instruction: String => "system_instruction", "Option::is_none";
        mutable tools: Vec<WireTool> => "tools", "Option::is_none";
        mutable response_format: WireResponseFormat => "response_format", "Option::is_none";
        mutable stream: Bool<true> => "stream";
        mutable store: bool => "store";
        mutable generation_config: WireGenerationConfig => "generation_config";
    }
}

record! {
    exported named data GeminiThoughtState {
        mutable signature: String => "signature", "Option::is_none";
        mutable summary: ReadonlyArray<WireContent> => "summary", "Option::is_none";
    }
}

record! {
    exported named data WireAnnotation
        index [entries: IndexField<symbols::Key, String, Unknown> => index] {
        mutable r#type: String => "type", "Option::is_none";
        mutable url: String => "url", "Option::is_none";
        mutable title: String => "title", "Option::is_none";
        mutable start_index: f64 => "start_index", "Option::is_none";
        mutable end_index: f64 => "end_index", "Option::is_none";
    }
}
