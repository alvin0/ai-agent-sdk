use super::*;

literals! {
    #[doc = "Detail level requested for an input image."]
    exported named WireImageDetail {
        Auto => "auto",
        Low => "low",
        High => "high",
    }
}

literals! {
    internal inline WireContentPartTextType {
        Text => "text",
    }
}

record! {
    internal inline data WireContentPartText {
        mutable r#type: WireContentPartTextType => "type";
        mutable text: String => "text";
    }
}

literals! {
    internal inline WireContentPartImageUrlType {
        ImageUrl => "image_url",
    }
}

record! {
    internal inline data WireContentPartImageUrlImageUrl {
        mutable url: String => "url";
        mutable detail: WireImageDetail => "detail", "Option::is_none";
    }
}

record! {
    internal inline data WireContentPartImageUrl {
        mutable r#type: WireContentPartImageUrlType => "type";
        mutable image_url: WireContentPartImageUrlImageUrl => "image_url";
    }
}

union! {
    #[doc = "One part of a multimodal message's content."]
    exported named data WireContentPart {
        Text(WireContentPartText),
        ImageUrl(WireContentPartImageUrl),
    }
}

literals! {
    internal inline WireToolCallType {
        Function => "function",
    }
}

record! {
    internal inline data WireToolCallFunction {
        mutable name: String => "name";
        #[doc = "JSON-encoded STRING, verbatim."]
        mutable arguments: String => "arguments";
    }
}

record! {
    #[doc = "A tool call as the assistant turn carries it."]
    #[doc = ""]
    #[doc = "`arguments` is a JSON-encoded STRING, not an object. When replaying a prior"]
    #[doc = "turn the string is sent back BYTE-FOR-BYTE as received: a"]
    #[doc = "`JSON.parse`/`JSON.stringify` round-trip reorders keys and renormalizes"]
    #[doc = "numbers, and some models use that exact string as context."]
    exported named data WireToolCall {
        mutable id: String => "id";
        mutable r#type: WireToolCallType => "type";
        mutable function: WireToolCallFunction => "function";
    }
}

literals! {
    internal inline WireMessageObjectRole {
        System => "system",
        Developer => "developer",
    }
}

record! {
    internal inline data WireMessageObject {
        #[doc = "`developer` is the newer spelling; which one to use is a dialect knob."]
        mutable role: WireMessageObjectRole => "role";
        mutable content: String => "content";
    }
}

literals! {
    internal inline WireMessageObject2Role {
        User => "user",
    }
}

record! {
    internal inline data WireMessageObject2 {
        mutable role: WireMessageObject2Role => "role";
        mutable content: Either<String, Vec<WireContentPart>> => "content";
    }
}

literals! {
    internal inline WireMessageObject3Role {
        Assistant => "assistant",
    }
}

record! {
    internal inline data WireMessageObject3 {
        mutable role: WireMessageObject3Role => "role";
        #[doc = "Absent or null on a turn that only called tools."]
        mutable content: Either<String, Null> => "content", "Option::is_none";
        mutable tool_calls: Vec<WireToolCall> => "tool_calls", "Option::is_none";
        #[doc = "Earlier reasoning, replayed per `dialect.reasoningReplay` (non-standard)."]
        mutable reasoning_content: String => "reasoning_content", "Option::is_none";
        mutable reasoning: String => "reasoning", "Option::is_none";
    }
}

literals! {
    internal inline WireMessageObject4Role {
        Tool => "tool",
    }
}

record! {
    internal inline data WireMessageObject4 {
        mutable role: WireMessageObject4Role => "role";
        #[doc = "Correlates with the `id` of the assistant's tool call."]
        mutable tool_call_id: String => "tool_call_id";
        mutable content: String => "content";
    }
}

union! {
    #[doc = "One entry of the `messages` array."]
    #[doc = ""]
    #[doc = "Note the shape of the conversation: unlike the Responses API's flat item"]
    #[doc = "list, this is a list of MESSAGES. A tool result is its own message with"]
    #[doc = "`role: 'tool'` correlated by `tool_call_id`, and an assistant turn that spoke"]
    #[doc = "and called two tools stays a single message carrying both `content` and"]
    #[doc = "`tool_calls`."]
    exported named data WireMessage {
        Object(WireMessageObject),
        Object2(WireMessageObject2),
        Object3(WireMessageObject3),
        Object4(WireMessageObject4),
    }
}

literals! {
    internal inline WireFunctionToolType {
        Function => "function",
    }
}

record! {
    internal inline data WireFunctionToolFunction {
        mutable name: String => "name";
        mutable description: String => "description", "Option::is_none";
        mutable parameters: Record<String, Unknown> => "parameters", "Option::is_none";
        mutable strict: bool => "strict", "Option::is_none";
    }
}

record! {
    #[doc = "A function tool, nested under a `function` key rather than flat."]
    exported named data WireFunctionTool {
        mutable r#type: WireFunctionToolType => "type";
        mutable function: WireFunctionToolFunction => "function";
    }
}

alias! {
    exported WireTool = WireFunctionTool;
}

literals! {
    internal inline WireToolChoiceAuto {
        Auto => "auto",
    }
}

literals! {
    internal inline WireToolChoiceNone {
        None => "none",
    }
}

literals! {
    internal inline WireToolChoiceRequired {
        Required => "required",
    }
}

literals! {
    internal inline WireToolChoiceFunctionType {
        Function => "function",
    }
}

record! {
    internal inline data WireToolChoiceFunctionFunction {
        mutable name: String => "name";
    }
}

record! {
    internal inline data WireToolChoiceFunction {
        mutable r#type: WireToolChoiceFunctionType => "type";
        mutable function: WireToolChoiceFunctionFunction => "function";
    }
}

union! {
    #[doc = "How the model must choose among the offered tools."]
    exported named data WireToolChoice {
        Auto(WireToolChoiceAuto),
        None(WireToolChoiceNone),
        Required(WireToolChoiceRequired),
        Function(WireToolChoiceFunction),
    }
}

literals! {
    internal inline WireResponseFormatTextType {
        Text => "text",
    }
}

record! {
    internal inline data WireResponseFormatText {
        mutable r#type: WireResponseFormatTextType => "type";
    }
}

literals! {
    internal inline WireResponseFormatJsonObjectType {
        JsonObject => "json_object",
    }
}

record! {
    internal inline data WireResponseFormatJsonObject {
        mutable r#type: WireResponseFormatJsonObjectType => "type";
    }
}

literals! {
    internal inline WireResponseFormatJsonSchemaType {
        JsonSchema => "json_schema",
    }
}

record! {
    internal inline data WireResponseFormatJsonSchemaJsonSchema {
        mutable name: String => "name";
        mutable schema: Readonly<Record<String, Unknown>> => "schema";
        mutable strict: Bool<true> => "strict";
    }
}

record! {
    internal inline data WireResponseFormatJsonSchema {
        mutable r#type: WireResponseFormatJsonSchemaType => "type";
        mutable json_schema: WireResponseFormatJsonSchemaJsonSchema => "json_schema";
    }
}

union! {
    #[doc = "Output format controls."]
    exported named data WireResponseFormat {
        Text(WireResponseFormatText),
        JsonObject(WireResponseFormatJsonObject),
        JsonSchema(WireResponseFormatJsonSchema),
    }
}

record! {
    #[doc = "Streaming extras."]
    exported named data WireStreamOptions {
        mutable include_usage: bool => "include_usage", "Option::is_none";
    }
}

literals! {
    internal inline WireRequestThinkingType {
        Enabled => "enabled",
        Disabled => "disabled",
    }
}

record! {
    internal inline data WireRequestThinking {
        mutable r#type: WireRequestThinkingType => "type";
    }
}

record! {
    #[doc = "The request body."]
    #[doc = ""]
    #[doc = "Every optional field here is gated by a {@link ChatCompletionsDialect} flag,"]
    #[doc = "and a disabled flag means the key is ABSENT — never `null`, never a default"]
    #[doc = "value. Some gateways reject unknown-but-null keys outright, and a default"]
    #[doc = "value silently changes behaviour the caller never asked for."]
    exported named data WireRequest {
        mutable model: String => "model";
        mutable messages: Vec<WireMessage> => "messages";
        mutable stream: bool => "stream";
        mutable stream_options: WireStreamOptions => "stream_options", "Option::is_none";
        #[doc = "Present under whichever name `dialect.maxTokensField` names."]
        mutable max_tokens: f64 => "max_tokens", "Option::is_none";
        #[doc = "The reasoning-model spelling of the same cap."]
        mutable max_completion_tokens: f64 => "max_completion_tokens", "Option::is_none";
        mutable temperature: f64 => "temperature", "Option::is_none";
        mutable top_p: f64 => "top_p", "Option::is_none";
        mutable frequency_penalty: f64 => "frequency_penalty", "Option::is_none";
        mutable presence_penalty: f64 => "presence_penalty", "Option::is_none";
        mutable stop: Either<String, Vec<String>> => "stop", "Option::is_none";
        mutable seed: f64 => "seed", "Option::is_none";
        mutable reasoning_effort: String => "reasoning_effort", "Option::is_none";
        #[doc = "Sent alongside `reasoning_effort` by `dialect.reasoningFormat: 'deepseek'`."]
        mutable thinking: WireRequestThinking => "thinking", "Option::is_none";
        mutable tools: Vec<WireTool> => "tools", "Option::is_none";
        mutable tool_choice: WireToolChoice => "tool_choice", "Option::is_none";
        mutable parallel_tool_calls: bool => "parallel_tool_calls", "Option::is_none";
        mutable response_format: WireResponseFormat => "response_format", "Option::is_none";
        #[doc = "Stable key letting the endpoint reuse a cached prompt prefix."]
        mutable prompt_cache_key: String => "prompt_cache_key", "Option::is_none";
        mutable user: String => "user", "Option::is_none";
    }
}

record! {
    #[doc = "Cached-token breakdown of the prompt count."]
    exported named data WirePromptTokensDetails {
        #[doc = "Portion of `prompt_tokens` served from cache — a SUBSET, not an addition."]
        mutable cached_tokens: f64 => "cached_tokens", "Option::is_none";
    }
}

record! {
    #[doc = "Reasoning breakdown of the completion count."]
    exported named data WireCompletionTokensDetails {
        mutable reasoning_tokens: f64 => "reasoning_tokens", "Option::is_none";
    }
}
