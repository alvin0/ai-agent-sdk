use super::*;

record! {
    #[doc = "Token accounting as Chat Completions reports it."]
    exported named data WireUsage {
        mutable prompt_tokens: f64 => "prompt_tokens", "Option::is_none";
        mutable prompt_tokens_details:
            Either<WirePromptTokensDetails, Null> => "prompt_tokens_details", "Option::is_none";
        mutable completion_tokens: f64 => "completion_tokens", "Option::is_none";
        mutable completion_tokens_details:
            Either<WireCompletionTokensDetails, Null> => "completion_tokens_details", "Option::is_none";
        mutable total_tokens: f64 => "total_tokens", "Option::is_none";
    }
}

literals! {
    #[doc = "Why a choice stopped."]
    #[doc = ""]
    #[doc = "A value other than `null` is the TERMINAL FINISH of the stream. `[DONE]` is"]
    #[doc = "not: a truncated stream ends without ever producing one of these, and it is"]
    #[doc = "indistinguishable from a short answer unless the translator insists on"]
    #[doc = "seeing it."]
    exported named WireFinishReason {
        Stop => "stop",
        Length => "length",
        ToolCalls => "tool_calls",
        ContentFilter => "content_filter",
        FunctionCall => "function_call",
    }
}

literals! {
    internal inline WireToolCallDeltaType {
        Function => "function",
    }
}

record! {
    internal inline data WireToolCallDeltaFunction {
        mutable name: String => "name", "Option::is_none";
        #[doc = "One fragment of the JSON string. Concatenate; do not parse."]
        mutable arguments: String => "arguments", "Option::is_none";
    }
}

record! {
    #[doc = "A tool-call fragment inside a streaming delta."]
    #[doc = ""]
    #[doc = "`index` is the correlation key, NOT `id`: `id` and `function.name` arrive"]
    #[doc = "once, usually on the first fragment, while `function.arguments` arrives in"]
    #[doc = "many fragments that carry only `index`."]
    exported named data WireToolCallDelta {
        mutable index: f64 => "index";
        mutable id: String => "id", "Option::is_none";
        mutable r#type: WireToolCallDeltaType => "type", "Option::is_none";
        mutable function: WireToolCallDeltaFunction => "function", "Option::is_none";
    }
}

literals! {
    internal inline WireChoiceDeltaRole {
        Assistant => "assistant",
    }
}

record! {
    #[doc = "The incremental payload of one streamed choice."]
    exported named data WireChoiceDelta {
        mutable role: WireChoiceDeltaRole => "role", "Option::is_none";
        mutable content: Either<String, Null> => "content", "Option::is_none";
        mutable refusal: Either<String, Null> => "refusal", "Option::is_none";
        #[doc = "Non-standard but widely emitted by reasoning-capable endpoints."]
        mutable reasoning_content: Either<String, Null> => "reasoning_content", "Option::is_none";
        #[doc = "The same thing under the spelling OpenRouter, Ollama and newer vLLM emit."]
        mutable reasoning: Either<String, Null> => "reasoning", "Option::is_none";
        mutable tool_calls: Vec<WireToolCallDelta> => "tool_calls", "Option::is_none";
    }
}

record! {
    #[doc = "One streamed choice."]
    exported named data WireStreamChoice {
        mutable index: f64 => "index", "Option::is_none";
        mutable delta: WireChoiceDelta => "delta", "Option::is_none";
        mutable finish_reason: Either<WireFinishReason, Null> => "finish_reason", "Option::is_none";
    }
}

record! {
    #[doc = "One decoded `data:` payload of the stream."]
    #[doc = ""]
    #[doc = "The usage-bearing final chunk has `choices: []`, so an empty `choices` array"]
    #[doc = "is normal traffic rather than a malformed event."]
    exported named data WireStreamChunk {
        mutable id: String => "id", "Option::is_none";
        mutable object: String => "object", "Option::is_none";
        mutable created: f64 => "created", "Option::is_none";
        mutable model: String => "model", "Option::is_none";
        mutable choices: Vec<WireStreamChoice> => "choices", "Option::is_none";
        mutable usage: Either<WireUsage, Null> => "usage", "Option::is_none";
        #[doc = "Some gateways inline an error into the stream instead of failing the HTTP call."]
        mutable error: Either<WireErrorBody, Null> => "error", "Option::is_none";
    }
}

record! {
    internal inline data WireChoiceMessage {
        mutable role: String => "role", "Option::is_none";
        mutable content: Either<String, Null> => "content", "Option::is_none";
        mutable refusal: Either<String, Null> => "refusal", "Option::is_none";
        mutable tool_calls: Vec<WireToolCall> => "tool_calls", "Option::is_none";
    }
}

record! {
    #[doc = "One choice of a non-streamed response."]
    exported named data WireChoice {
        mutable index: f64 => "index", "Option::is_none";
        mutable message: WireChoiceMessage => "message", "Option::is_none";
        mutable finish_reason: Either<WireFinishReason, Null> => "finish_reason", "Option::is_none";
    }
}

record! {
    #[doc = "A non-streamed response body."]
    exported named data WireResponse {
        mutable id: String => "id", "Option::is_none";
        mutable object: String => "object", "Option::is_none";
        mutable created: f64 => "created", "Option::is_none";
        mutable model: String => "model", "Option::is_none";
        mutable choices: Vec<WireChoice> => "choices", "Option::is_none";
        mutable usage: Either<WireUsage, Null> => "usage", "Option::is_none";
        mutable error: Either<WireErrorBody, Null> => "error", "Option::is_none";
    }
}

record! {
    #[doc = "The error payload of an HTTP error body, and of inline stream errors."]
    exported named data WireErrorBody {
        mutable r#type: String => "type", "Option::is_none";
        mutable code: Either<String, f64> => "code", "Option::is_none";
        mutable message: String => "message", "Option::is_none";
        #[doc = "FastAPI-style reason, read when there is no `message`."]
        mutable detail: String => "detail", "Option::is_none";
        #[doc = "Gateway-specific reason beside a generic `message` (e.g. FPT AI Marketplace)."]
        mutable description: String => "description", "Option::is_none";
        mutable param: Either<String, Null> => "param", "Option::is_none";
    }
}

union! {
    internal inline data WireErrorResponseError {
        WireErrorBody(WireErrorBody),
        String(String),
        Variant(Null),
    }
}

record! {
    #[doc = "An HTTP error response body, which nests the payload under `error`."]
    exported named data WireErrorResponse {
        mutable error: WireErrorResponseError => "error", "Option::is_none";
    }
}

literals! {
    internal inline ChatCompletionsDialectMaxTokensFieldMaxTokens {
        MaxTokens => "max_tokens",
    }
}

literals! {
    internal inline ChatCompletionsDialectMaxTokensFieldMaxCompletionTokens {
        MaxCompletionTokens => "max_completion_tokens",
    }
}

union! {
    internal inline data ChatCompletionsDialectMaxTokensField {
        MaxTokens(ChatCompletionsDialectMaxTokensFieldMaxTokens),
        MaxCompletionTokens(ChatCompletionsDialectMaxTokensFieldMaxCompletionTokens),
        Variant(Bool<false>),
    }
}

literals! {
    internal inline ChatCompletionsDialectStructuredOutputsJsonSchema {
        JsonSchema => "json-schema",
    }
}

literals! {
    internal inline ChatCompletionsDialectStructuredOutputsJsonObject {
        JsonObject => "json-object",
    }
}

union! {
    internal inline data ChatCompletionsDialectStructuredOutputs {
        JsonSchema(ChatCompletionsDialectStructuredOutputsJsonSchema),
        JsonObject(ChatCompletionsDialectStructuredOutputsJsonObject),
        Variant(Bool<false>),
    }
}

literals! {
    internal inline ChatCompletionsDialectSystemRole {
        System => "system",
        Developer => "developer",
    }
}

literals! {
    internal inline ChatCompletionsDialectReasoningFormatOpenai {
        Openai => "openai",
    }
}

literals! {
    internal inline ChatCompletionsDialectReasoningFormatDeepseek {
        Deepseek => "deepseek",
    }
}

union! {
    internal inline data ChatCompletionsDialectReasoningFormat {
        Openai(ChatCompletionsDialectReasoningFormatOpenai),
        Deepseek(ChatCompletionsDialectReasoningFormatDeepseek),
        Variant(Bool<false>),
    }
}

literals! {
    internal inline ChatCompletionsDialectReasoningReplayAuto {
        Auto => "auto",
    }
}

literals! {
    internal inline ChatCompletionsDialectReasoningReplayReasoningContent {
        ReasoningContent => "reasoning_content",
    }
}

literals! {
    internal inline ChatCompletionsDialectReasoningReplayReasoning {
        Reasoning => "reasoning",
    }
}

union! {
    internal inline data ChatCompletionsDialectReasoningReplay {
        Auto(ChatCompletionsDialectReasoningReplayAuto),
        ReasoningContent(ChatCompletionsDialectReasoningReplayReasoningContent),
        Reasoning(ChatCompletionsDialectReasoningReplayReasoning),
        Variant(Bool<false>),
    }
}

record! {
    #[doc = "The set of differences between endpoints that speak Chat Completions."]
    #[doc = ""]
    #[doc = "Expressed as data rather than as subclasses because the differences are all"]
    #[doc = "\"send this field, under this name, or not at all\" — behaviour is identical."]
    #[doc = "Every flag maps one-to-one onto the presence of a wire field, and a disabled"]
    #[doc = "flag means the field is absent from the body entirely."]
    exported named data ChatCompletionsDialect {
        #[doc = "Send `temperature`, `top_p`, `frequency_penalty`, `presence_penalty`."]
        readonly sampling: bool => "sampling";
        #[doc = "Name of the output-length field; `false` sends no field at all."]
        #[doc = ""]
        #[doc = "A three-value enum rather than a boolean because this is exactly where"]
        #[doc = "OpenAI-compatible endpoints split into two families: newer reasoning models"]
        #[doc = "reject `max_tokens` and require `max_completion_tokens`, while older"]
        #[doc = "gateways only understand `max_tokens`. A boolean would force each provider"]
        #[doc = "to fork the translator; an enum keeps one."]
        readonly max_tokens_field: ChatCompletionsDialectMaxTokensField => "maxTokensField";
        #[doc = "`response_format` support, three-state."]
        #[doc = ""]
        #[doc = "`'json-schema'` sends the full schema with `strict: true`,"]
        #[doc = "`'json-object'` sends only `{ type: 'json_object' }` for endpoints that"]
        #[doc = "accept JSON mode but not schemas, and `false` sends nothing."]
        readonly structured_outputs: ChatCompletionsDialectStructuredOutputs => "structuredOutputs";
        #[doc = "Send `tools` + `tool_choice`."]
        readonly tools: bool => "tools";
        #[doc = "Send `parallel_tool_calls`."]
        readonly parallel_tool_calls: bool => "parallelToolCalls";
        #[doc = "Send `stream_options: { include_usage: true }`."]
        readonly stream_usage: bool => "streamUsage";
        #[doc = "Role the system prompt travels under in `messages[0]`."]
        readonly system_role: ChatCompletionsDialectSystemRole => "systemRole";
        #[doc = "Send `stop`."]
        readonly stop: bool => "stop";
        #[doc = "Send `seed`."]
        readonly seed: bool => "seed";
        #[doc = "How this endpoint wants to be told how hard to think, or `false` to send"]
        #[doc = "nothing regardless of the effort the caller asked for."]
        #[doc = ""]
        #[doc = "`'openai'` sends `reasoning_effort` alone (the value passed through"]
        #[doc = "verbatim — see decision 1 in the redesign plan). `'deepseek'` matches an"]
        #[doc = "endpoint that reasons unless told not to: every effort except `'off'`"]
        #[doc = "sends `thinking: {type: 'enabled'}` beside `reasoning_effort`, and"]
        #[doc = "`'off'` sends `thinking: {type: 'disabled'}` and omits `reasoning_effort`"]
        #[doc = "entirely, mirroring `.temp/deepseek-harness`'s `thinkingFormat: 'deepseek'`"]
        #[doc = "(battle-tested there, not guessed here)."]
        #[doc = ""]
        #[doc = "`'openrouter' | 'qwen'` are deliberately NOT implemented yet: this SDK"]
        #[doc = "has no live credentials or verified wire capture for either endpoint's"]
        #[doc = "reasoning field, and decision 7 (honest behaviour, no guessing) rules out"]
        #[doc = "shipping an unverified shape under a name that promises otherwise."]
        readonly reasoning_format: ChatCompletionsDialectReasoningFormat => "reasoningFormat";
        #[doc = "Whether, and how, the model's own reasoning is sent back on assistant"]
        #[doc = "messages of the CURRENT turn (after the latest user message). `'auto'` (also when absent)"]
        #[doc = "replays only reasoning this protocol read from the same model and endpoint, the way it"]
        #[doc = "arrived (`reasoning_content`, `reasoning`, or `<think>` tags in `content`)."]
        #[doc = "A field name forces that field for any reasoning; `false` never replays. See `reasoning.ts`."]
        readonly reasoning_replay: ChatCompletionsDialectReasoningReplay => "reasoningReplay", "Option::is_none";
        #[doc = "Prompt-cache key, sent when the endpoint accepts one."]
        readonly prompt_cache_key: String => "promptCacheKey", "Option::is_none";
        #[doc = "Endpoint path appended to the base URL."]
        #[doc = ""]
        #[doc = "Configurable because a gateway is free to mount the endpoint elsewhere, and"]
        #[doc = "hard-coding the path would make such a gateway unreachable without forking"]
        #[doc = "the protocol."]
        readonly path: String => "path";
    }
}
