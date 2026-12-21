use super::*;

record! {
    #[doc = "One request message. Only `user` and `assistant` exist; system text is a top-level field."]
    exported named data WireMessage {
        mutable role: WireMessageRole => "role";
        mutable content: Vec<WireRequestBlock> => "content";
    }
}

record! {
    #[doc = "A host function offered to the model."]
    exported named data WireFunctionTool {
        mutable name: String => "name";
        mutable description: String => "description";
        mutable input_schema: Record<String, Unknown> => "input_schema";
    }
}

literals! {
    internal inline WireWebSearchToolType {
        WebSearch20250305 => "web_search_20250305",
    }
}

literals! {
    internal inline WireWebSearchToolName {
        WebSearch => "web_search",
    }
}

literals! {
    internal inline WireWebSearchToolUserLocationType {
        Approximate => "approximate",
    }
}

record! {
    internal inline data WireWebSearchToolUserLocation {
        mutable r#type: WireWebSearchToolUserLocationType => "type";
        mutable city: String => "city", "Option::is_none";
        mutable region: String => "region", "Option::is_none";
        mutable country: String => "country", "Option::is_none";
        mutable timezone: String => "timezone", "Option::is_none";
    }
}

record! {
    #[doc = "Anthropic-hosted web search."]
    exported named data WireWebSearchTool {
        mutable r#type: WireWebSearchToolType => "type";
        mutable name: WireWebSearchToolName => "name";
        mutable max_uses: f64 => "max_uses", "Option::is_none";
        mutable allowed_domains: Vec<String> => "allowed_domains", "Option::is_none";
        mutable blocked_domains: Vec<String> => "blocked_domains", "Option::is_none";
        mutable user_location: WireWebSearchToolUserLocation => "user_location", "Option::is_none";
    }
}

record! {
    internal inline data WireToolShapePart2 {
        mutable cache_control: WireCacheControl => "cache_control", "Option::is_none";
    }
}

alias! {
    exported WireTool = And<Paren<Either<WireFunctionTool, WireWebSearchTool>>, WireToolShapePart2>;
}

literals! {
    internal inline WireSystemBlockType {
        Text => "text",
    }
}

record! {
    #[doc = "A `system` block, when caching needs one to attach a breakpoint to."]
    exported named data WireSystemBlock {
        mutable r#type: WireSystemBlockType => "type";
        mutable text: String => "text";
        mutable cache_control: WireCacheControl => "cache_control", "Option::is_none";
    }
}

literals! {
    internal inline WireToolChoiceAutoType {
        Auto => "auto",
    }
}

record! {
    internal inline data WireToolChoiceAuto {
        mutable r#type: WireToolChoiceAutoType => "type";
    }
}

literals! {
    internal inline WireToolChoiceAnyType {
        Any => "any",
    }
}

record! {
    internal inline data WireToolChoiceAny {
        mutable r#type: WireToolChoiceAnyType => "type";
    }
}

literals! {
    internal inline WireToolChoiceNoneType {
        None => "none",
    }
}

record! {
    internal inline data WireToolChoiceNone {
        mutable r#type: WireToolChoiceNoneType => "type";
    }
}

literals! {
    internal inline WireToolChoiceToolType {
        Tool => "tool",
    }
}

record! {
    internal inline data WireToolChoiceTool {
        mutable r#type: WireToolChoiceToolType => "type";
        mutable name: String => "name";
    }
}

union! {
    #[doc = "How the model must choose among the offered tools."]
    exported named data WireToolChoice {
        Auto(WireToolChoiceAuto),
        Any(WireToolChoiceAny),
        None(WireToolChoiceNone),
        Tool(WireToolChoiceTool),
    }
}

literals! {
    internal inline WireThinkingAdaptiveType {
        Adaptive => "adaptive",
    }
}

record! {
    internal inline data WireThinkingAdaptive {
        mutable r#type: WireThinkingAdaptiveType => "type";
    }
}

literals! {
    internal inline WireThinkingEnabledType {
        Enabled => "enabled",
    }
}

record! {
    internal inline data WireThinkingEnabled {
        mutable r#type: WireThinkingEnabledType => "type";
        mutable budget_tokens: f64 => "budget_tokens";
    }
}

literals! {
    internal inline WireThinkingDisabledType {
        Disabled => "disabled",
    }
}

record! {
    internal inline data WireThinkingDisabled {
        mutable r#type: WireThinkingDisabledType => "type";
    }
}

union! {
    #[doc = "Extended-thinking configuration."]
    exported named data WireThinking {
        Adaptive(WireThinkingAdaptive),
        Enabled(WireThinkingEnabled),
        Disabled(WireThinkingDisabled),
    }
}

literals! {
    internal inline WireOutputConfigFormatType {
        JsonSchema => "json_schema",
    }
}

record! {
    internal inline data WireOutputConfigFormat {
        mutable r#type: WireOutputConfigFormatType => "type";
        mutable schema: Readonly<Record<String, Unknown>> => "schema";
    }
}

record! {
    exported named data WireOutputConfig {
        mutable format: WireOutputConfigFormat => "format", "Option::is_none";
        #[doc = "The GA reasoning-effort field: `\"low\" | \"medium\" | \"high\" | \"xhigh\" | \"max\"`, sent \
            verbatim."]
        mutable effort: String => "effort", "Option::is_none";
    }
}

record! {
    #[doc = "The request body."]
    exported named data WireRequest {
        mutable model: String => "model";
        #[doc = "REQUIRED by this API, unlike most others — the adapter always resolves one."]
        mutable max_tokens: f64 => "max_tokens";
        mutable messages: Vec<WireMessage> => "messages";
        #[doc = "A plain string, or blocks when a cache breakpoint needs to attach to one."]
        mutable system: Either<String, Vec<WireSystemBlock>> => "system", "Option::is_none";
        mutable tools: Vec<WireTool> => "tools", "Option::is_none";
        mutable tool_choice: WireToolChoice => "tool_choice", "Option::is_none";
        mutable temperature: f64 => "temperature", "Option::is_none";
        mutable top_p: f64 => "top_p", "Option::is_none";
        mutable stop_sequences: Vec<String> => "stop_sequences", "Option::is_none";
        mutable thinking: WireThinking => "thinking", "Option::is_none";
        mutable output_config: WireOutputConfig => "output_config", "Option::is_none";
        mutable stream: bool => "stream", "Option::is_none";
    }
}

record! {
    #[doc = "Token accounting."]
    #[doc = ""]
    #[doc = "`input_tokens` already EXCLUDES cached tokens, which is why this adapter passes"]
    #[doc = "the counts through unchanged — providers that fold cache hits into one prompt"]
    #[doc = "total have to subtract them back out to honour the SDK's disjoint convention."]
    exported named data WireUsage {
        mutable input_tokens: f64 => "input_tokens", "Option::is_none";
        mutable output_tokens: f64 => "output_tokens", "Option::is_none";
        mutable cache_creation_input_tokens: Either<f64, Null> => "cache_creation_input_tokens", "Option::is_none";
        mutable cache_read_input_tokens: Either<f64, Null> => "cache_read_input_tokens", "Option::is_none";
    }
}

literals! {
    #[doc = "Why generation stopped."]
    exported named WireStopReason {
        EndTurn => "end_turn",
        MaxTokens => "max_tokens",
        StopSequence => "stop_sequence",
        ToolUse => "tool_use",
        PauseTurn => "pause_turn",
        Refusal => "refusal",
    }
}

literals! {
    internal inline WireResponseBlockTextType {
        Text => "text",
    }
}

record! {
    internal inline data WireResponseBlockText {
        mutable r#type: WireResponseBlockTextType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireResponseBlockThinkingType {
        Thinking => "thinking",
    }
}

record! {
    internal inline data WireResponseBlockThinking {
        mutable r#type: WireResponseBlockThinkingType => "type";
        mutable thinking: String => "thinking";
        mutable signature: String => "signature", "Option::is_none";
    }
}

literals! {
    internal inline WireResponseBlockRedactedThinkingType {
        RedactedThinking => "redacted_thinking",
    }
}

record! {
    internal inline data WireResponseBlockRedactedThinking {
        mutable r#type: WireResponseBlockRedactedThinkingType => "type";
        mutable data: String => "data";
    }
}

literals! {
    internal inline WireResponseBlockToolUseType {
        ToolUse => "tool_use",
    }
}

record! {
    internal inline data WireResponseBlockToolUse {
        mutable r#type: WireResponseBlockToolUseType => "type";
        mutable id: String => "id";
        mutable name: String => "name";
        mutable input: Unknown => "input";
    }
}

union! {
    #[doc = "A response-side content block, as `content_block_start` announces it."]
    exported named data WireResponseBlock {
        Text(WireResponseBlockText),
        Thinking(WireResponseBlockThinking),
        RedactedThinking(WireResponseBlockRedactedThinking),
        ToolUse(WireResponseBlockToolUse),
        WireServerToolUseBlock(WireServerToolUseBlock),
        WireWebSearchToolResultBlock(WireWebSearchToolResultBlock),
    }
}

literals! {
    internal inline WireDeltaTextDeltaType {
        TextDelta => "text_delta",
    }
}

record! {
    internal inline data WireDeltaTextDelta {
        mutable r#type: WireDeltaTextDeltaType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireDeltaInputJsonDeltaType {
        InputJsonDelta => "input_json_delta",
    }
}

record! {
    internal inline data WireDeltaInputJsonDelta {
        mutable r#type: WireDeltaInputJsonDeltaType => "type";
        mutable partial_json: String => "partial_json";
    }
}

literals! {
    internal inline WireDeltaThinkingDeltaType {
        ThinkingDelta => "thinking_delta",
    }
}

record! {
    internal inline data WireDeltaThinkingDelta {
        mutable r#type: WireDeltaThinkingDeltaType => "type";
        mutable thinking: String => "thinking";
    }
}
