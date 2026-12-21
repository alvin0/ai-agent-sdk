use super::*;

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
    internal inline data WireToolChoiceFunction {
        mutable r#type: WireToolChoiceFunctionType => "type";
        mutable name: String => "name";
    }
}

record! {
    internal inline data WireToolChoiceObject {
        mutable r#type: String => "type";
    }
}

union! {
    #[doc = "How the model must choose among the offered tools."]
    exported named data WireToolChoice {
        Auto(WireToolChoiceAuto),
        None(WireToolChoiceNone),
        Required(WireToolChoiceRequired),
        Function(WireToolChoiceFunction),
        Object(WireToolChoiceObject),
    }
}

literals! {
    internal inline WireReasoningSummary2 {
        Auto => "auto",
        Concise => "concise",
        Detailed => "detailed",
        None => "none",
    }
}

record! {
    #[doc = "Reasoning controls."]
    exported named data WireReasoning {
        mutable effort: String => "effort", "Option::is_none";
        mutable summary: WireReasoningSummary2 => "summary", "Option::is_none";
    }
}

literals! {
    internal inline WireTextControlsVerbosity {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

record! {
    #[doc = "Output text controls."]
    exported named data WireTextControls {
        mutable format: WireTextFormat => "format", "Option::is_none";
        mutable verbosity: WireTextControlsVerbosity => "verbosity", "Option::is_none";
    }
}

literals! {
    internal inline WireTextFormatTextType {
        Text => "text",
    }
}

record! {
    internal inline data WireTextFormatText {
        mutable r#type: WireTextFormatTextType => "type";
    }
}

literals! {
    internal inline WireTextFormatJsonSchemaType {
        JsonSchema => "json_schema",
    }
}

record! {
    internal inline data WireTextFormatJsonSchema {
        mutable r#type: WireTextFormatJsonSchemaType => "type";
        mutable name: String => "name";
        mutable schema: Readonly<Record<String, Unknown>> => "schema";
        mutable strict: Bool<true> => "strict";
    }
}

union! {
    exported named data WireTextFormat {
        Text(WireTextFormatText),
        JsonSchema(WireTextFormatJsonSchema),
    }
}

record! {
    #[doc = "The request body."]
    exported named data WireRequest {
        mutable model: String => "model";
        #[doc = "System prompt. Its own field here, not a message item."]
        mutable instructions: String => "instructions", "Option::is_none";
        mutable input: Vec<WireInputItem> => "input";
        mutable tools: Vec<WireTool> => "tools", "Option::is_none";
        mutable tool_choice: WireToolChoice => "tool_choice", "Option::is_none";
        mutable parallel_tool_calls: bool => "parallel_tool_calls", "Option::is_none";
        mutable reasoning: WireReasoning => "reasoning", "Option::is_none";
        mutable text: WireTextControls => "text", "Option::is_none";
        #[doc = "Whether the provider retains the response server-side. Omitted for endpoints that reject the field."]
        mutable store: bool => "store", "Option::is_none";
        mutable stream: bool => "stream";
        #[doc = "Extra payloads to include, e.g. `reasoning.encrypted_content`."]
        mutable include: Vec<String> => "include", "Option::is_none";
        #[doc = "Stable key that lets the provider reuse a cached prompt prefix."]
        mutable prompt_cache_key: String => "prompt_cache_key", "Option::is_none";
        mutable max_output_tokens: f64 => "max_output_tokens", "Option::is_none";
        mutable temperature: f64 => "temperature", "Option::is_none";
        mutable top_p: f64 => "top_p", "Option::is_none";
    }
}

record! {
    #[doc = "Cached-token breakdown of the input count."]
    exported named data WireInputTokensDetails {
        #[doc = "Portion of `input_tokens` served from cache — a SUBSET, not an addition."]
        mutable cached_tokens: f64 => "cached_tokens", "Option::is_none";
        #[doc = "Codex-backend extension."]
        mutable cache_write_tokens: f64 => "cache_write_tokens", "Option::is_none";
    }
}

record! {
    #[doc = "Reasoning breakdown of the output count."]
    exported named data WireOutputTokensDetails {
        mutable reasoning_tokens: f64 => "reasoning_tokens", "Option::is_none";
    }
}

record! {
    #[doc = "Token accounting as the Responses API reports it."]
    exported named data WireUsage {
        mutable input_tokens: f64 => "input_tokens", "Option::is_none";
        mutable input_tokens_details: Either<WireInputTokensDetails, Null> => "input_tokens_details", "Option::is_none";
        mutable output_tokens: f64 => "output_tokens", "Option::is_none";
        mutable output_tokens_details:
            Either<WireOutputTokensDetails, Null> => "output_tokens_details", "Option::is_none";
        mutable total_tokens: f64 => "total_tokens", "Option::is_none";
    }
}

record! {
    #[doc = "A completed output item, as `response.output_item.done` delivers it."]
    exported named data WireOutputItem {
        mutable id: String => "id", "Option::is_none";
        mutable r#type: String => "type", "Option::is_none";
        mutable role: String => "role", "Option::is_none";
        mutable content: Unknown => "content", "Option::is_none";
        mutable summary: Unknown => "summary", "Option::is_none";
        mutable encrypted_content: Either<String, Null> => "encrypted_content", "Option::is_none";
        mutable call_id: String => "call_id", "Option::is_none";
        mutable name: String => "name", "Option::is_none";
        mutable arguments: String => "arguments", "Option::is_none";
        mutable phase: String => "phase", "Option::is_none";
        mutable status: String => "status", "Option::is_none";
        mutable action: Unknown => "action", "Option::is_none";
        mutable result: Either<String, Null> => "result", "Option::is_none";
    }
}

record! {
    #[doc = "The error payload in `response.failed` and in HTTP error bodies."]
    exported named data WireErrorBody {
        mutable r#type: String => "type", "Option::is_none";
        mutable code: String => "code", "Option::is_none";
        mutable message: String => "message", "Option::is_none";
    }
}

record! {
    #[doc = "Why a response stopped short of completion."]
    exported named data WireIncompleteDetails {
        mutable reason: String => "reason", "Option::is_none";
    }
}

record! {
    #[doc = "The `response` object carried by lifecycle events."]
    exported named data WireResponse {
        mutable id: String => "id", "Option::is_none";
        mutable status: String => "status", "Option::is_none";
        mutable usage: Either<WireUsage, Null> => "usage", "Option::is_none";
        mutable error: Either<WireErrorBody, Null> => "error", "Option::is_none";
        mutable incomplete_details: Either<WireIncompleteDetails, Null> => "incomplete_details", "Option::is_none";
    }
}

record! {
    #[doc = "One decoded streaming event."]
    exported named data WireStreamEvent {
        mutable r#type: String => "type", "Option::is_none";
        mutable response: WireResponse => "response", "Option::is_none";
        mutable item: WireOutputItem => "item", "Option::is_none";
        mutable item_id: String => "item_id", "Option::is_none";
        mutable output_index: f64 => "output_index", "Option::is_none";
        mutable content_index: f64 => "content_index", "Option::is_none";
        mutable summary_index: f64 => "summary_index", "Option::is_none";
        mutable delta: String => "delta", "Option::is_none";
        mutable text: String => "text", "Option::is_none";
        mutable partial_image_b64: String => "partial_image_b64", "Option::is_none";
        mutable partial_image_index: f64 => "partial_image_index", "Option::is_none";
        #[doc = "Present on a top-level `error` event, which carries its fields inline."]
        mutable code: String => "code", "Option::is_none";
        mutable message: String => "message", "Option::is_none";
    }
}

literals! {
    internal inline ResponsesDialectReasoningSummary {
        Auto => "auto",
        Concise => "concise",
        Detailed => "detailed",
    }
}

record! {
    #[doc = "The narrow set of differences between the two endpoints that speak this"]
    #[doc = "protocol."]
    #[doc = ""]
    #[doc = "Expressed as data rather than as subclasses because the differences are all"]
    #[doc = "\"send this field or not\" — behaviour is identical."]
    exported named data ResponsesDialect {
        #[doc = "Whether `temperature` / `top_p` may be sent."]
        #[doc = ""]
        #[doc = "The ChatGPT-backed Codex endpoint has no such fields in its request schema,"]
        #[doc = "so sending them risks a rejection for no benefit."]
        readonly sampling: bool => "sampling";
        #[doc = "Whether `max_output_tokens` may be sent."]
        readonly max_output_tokens: bool => "maxOutputTokens";
        #[doc = "Whether the endpoint accepts `text.format` JSON Schema controls."]
        readonly structured_outputs: bool => "structuredOutputs";
        #[doc = "Value for `store`. Codex always sends false."]
        #[doc = "`undefined` omits the field entirely, for an endpoint that rejects it outright."]
        readonly store: bool => "store", "Option::is_none";
        #[doc = "Values for `include`."]
        readonly include: ReadonlyArray<String> => "include";
        #[doc = "Whether to ask for reasoning summaries, and how detailed."]
        readonly reasoning_summary: ResponsesDialectReasoningSummary => "reasoningSummary", "Option::is_none";
        #[doc = "Whether assistant message phase may be replayed on input."]
        readonly message_phase: bool => "messagePhase", "Option::is_none";
        #[doc = "Stable key letting the provider reuse a cached prompt prefix across turns."]
        #[doc = ""]
        #[doc = "A dialect knob rather than an adapter concern because `prompt_cache_key` is a"]
        #[doc = "field of THIS protocol; putting it here means any endpoint speaking Responses"]
        #[doc = "gets prefix caching without post-processing the serialized body."]
        readonly prompt_cache_key: String => "promptCacheKey", "Option::is_none";
    }
}

publish! {
    emit_0
    #[doc = "The OpenAI Responses API wire shapes, shared by the `openai` and `codex`"]
    #[doc = "providers."]
    #[doc = ""]
    #[doc = "Both speak the same protocol — Codex's own client dropped Chat Completions"]
    #[doc = "entirely (`wire_api = \"chat\"` is a hard error there now) — so the dialect"]
    #[doc = "differences are narrow enough to express as a profile rather than a second"]
    #[doc = "implementation. What actually differs is the base URL, the auth headers, and"]
    #[doc = "whether sampling knobs are accepted; see {@link ResponsesDialect}."]
    #[doc = ""]
    #[doc = "These types never leave this folder."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/providers/responses/wire"]
    imports []
    items [
        WireImageDetail,
        WireContentPart,
        WireTextAnnotation,
        WireReasoningSummary,
        WireReasoningContent,
        WireInputItem,
        WireFunctionTool,
        WireNativeTool,
        WireTool,
        WireToolChoice,
        WireReasoning,
        WireTextControls,
        WireTextFormat,
        WireRequest,
        WireInputTokensDetails,
        WireOutputTokensDetails,
        WireUsage,
        WireOutputItem,
        WireErrorBody,
        WireIncompleteDetails,
        WireResponse,
        WireStreamEvent,
        ResponsesDialect,
    ]
}
