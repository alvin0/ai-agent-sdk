use super::super::super::*;
use super::super::provider_http::transport_connection::HttpTransportConnection;

external! { host GenerateOptions => TypeGenerateOptions }
external! { data ModelModality => TypeModelModality }
external! { data ModelReasoningInfo => TypeModelReasoningInfo }
external! { data NativeToolName => TypeNativeToolName }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data SseEvent => TypeSseEvent }

record! {
    #[doc = "One model a provider's configuration advertises."]
    exported named data ProviderCatalogModel {
        #[doc = "Wire model id, passed to the provider verbatim."]
        mutable id: String => "id";
        #[doc = "Selector label; defaults to {@link id}."]
        mutable name: String => "name", "Option::is_none";
        #[doc = "Optional detail distinguishing similar variants."]
        mutable description: String => "description", "Option::is_none";
        #[doc = "Combined request/response capacity, when known."]
        mutable context_window: f64 => "contextWindow", "Option::is_none";
        #[doc = "Standard-price operating budget before a contextWindow override."]
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Known technical ceiling; overrides cannot exceed it."]
        mutable max_context_window: f64 => "maxContextWindow", "Option::is_none";
        #[doc = "Input-token threshold for long-context pricing, when known."]
        mutable standard_price_input_tokens: f64 => "standardPriceInputTokens", "Option::is_none";
        #[doc = "Per-request output cap for this model."]
        mutable max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Default output budget, independently of the ceiling. Falls back to maxTokens."]
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Accepted request modalities. Omission is UNKNOWN, not text-only — the"]
        #[doc = "registry fills the SDK's own permissive default (text + image + document)"]
        #[doc = "when neither this nor a runtime default names one. See RuntimeDefaults."]
        mutable input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        #[doc = "Modalities this model route may return."]
        mutable output_modalities: ReadonlyArray<ModelModality> => "outputModalities", "Option::is_none";
        #[doc = "Provider-native tools explicitly supported; omission means unknown."]
        mutable native_tools: ReadonlyArray<NativeToolName> => "nativeTools", "Option::is_none";
        #[doc = "Reasoning levels this model offers, when any."]
        mutable reasoning: ModelReasoningInfo => "reasoning", "Option::is_none";
        #[doc = "Extra headers for requests to this exact model; wins over the route's own, loses to the agent's."]
        mutable headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        #[doc = "Fields merged into this model's body; overrides the route and yields to the agent."]
        mutable body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
    }
}

record! {
    #[doc = "Everything needed to issue ONE generation request, captured as a single snapshot."]
    #[doc = ""]
    #[doc = "The transport half — endpoint, headers, bounds, retry policy — is"]
    #[doc = "{@link HttpTransportConnection} and is shared with every other pipeline in this"]
    #[doc = "package. What this interface adds is the part only generation has: the SSE"]
    #[doc = "decoding bounds and the advisory model catalog. The field set and the optionality"]
    #[doc = "of every field are unchanged from before the split, so existing provider"]
    #[doc = "configurations satisfy it exactly as they did."]
    #[doc = ""]
    #[doc = "The catalog stays here deliberately. Embedding routes carry a catalog with"]
    #[doc = "different semantics, and folding the two into one shape is precisely the"]
    #[doc = "conflation this split avoids."]
    exported named host HttpConnection
        extends [HttpTransportConnection]
        flatten [base: HttpTransportConnection] {
        #[doc = "Maximum idle interval while a read is outstanding."]
        readonly stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs";
        #[doc = "Maximum decoded SSE events accepted from one response."]
        readonly max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        #[doc = "Maximum characters accepted in one decoded SSE event."]
        readonly max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        #[doc = "Advisory catalog; requests are never restricted to it."]
        readonly models: ReadonlyArray<ProviderCatalogModel> => "models";
        #[doc = "Output cap applied when neither the caller nor the model entry names one."]
        #[doc = "Absent means this ROUTE names no default either — the registry's own"]
        #[doc = "RuntimeDefaults tier may still fill it; if nothing does, no cap is sent."]
        readonly default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Context capacity used when the selected model has no exact value. Absent"]
        #[doc = "means this route names no default either — the registry's own"]
        #[doc = "RuntimeDefaults/SDK-constant tier fills it instead of this connection."]
        readonly default_context_window: f64 => "defaultContextWindow", "Option::is_none";
    }
}

record! {
    #[doc = "What {@link HttpModelAdapter.buildBody} and `translate` receive."]
    exported named host ProviderRequest {
        #[doc = "The normalized request, with registry-resolved defaults already applied."]
        readonly options: GenerateOptions => "options";
        #[doc = "Exact model metadata for this call."]
        readonly model: ResolvedModelInfo => "model";
        #[doc = "The connection snapshot this call is bound to."]
        readonly connection: HttpConnection => "connection";
        #[doc = "Output cap to send. Absent when neither the caller, the model, nor the"]
        #[doc = "route names one — an endpoint that requires the field regardless (such as"]
        #[doc = "Anthropic's Messages API) supplies its own fallback at the protocol layer,"]
        #[doc = "not here."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Stable code-owned agent identity, when this call belongs to one and the caller supplied it."]
        readonly agent_id: String => "agentId", "Option::is_none";
        #[doc = "The agent's own body fields, when it configured one. Merged in by `buildBody`, agent wins over the \
            route."]
        readonly provider_options_body: Readonly<Record<String, Unknown>> => "providerOptionsBody", "Option::is_none";
    }
}

literals! {
    internal inline ProviderRequestLogRecordType {
        ProviderRequest => "provider-request",
    }
}

literals! {
    internal inline ProviderRequestLogRecordMethod {
        Post => "POST",
    }
}

record! {
    #[doc = "One exact wire request observed immediately before the shared pipeline calls `fetch`."]
    #[doc = "@deprecated High-risk compatibility diagnostics; prefer structured observation."]
    exported named data ProviderRequestLogRecord {
        #[doc = "Version of this durable/debug record shape."]
        readonly schema_version: Int<1> => "schemaVersion";
        readonly r#type: ProviderRequestLogRecordType => "type";
        #[doc = "Locally generated correlation id; providers may assign a different id later."]
        readonly id: String => "id";
        readonly timestamp: String => "timestamp";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly method: ProviderRequestLogRecordMethod => "method";
        readonly url: String => "url";
        #[doc = "Request headers with credentials and cookies replaced by `[REDACTED]`."]
        readonly headers: Readonly<Record<String, String>> => "headers";
        #[doc = "Exact protocol-serialized JSON body. This may contain prompts and tool output."]
        readonly body: Unknown => "body";
        readonly body_bytes: f64 => "bodyBytes";
    }
}

alias! {
    #[doc = "Optional observer for exact provider-wire requests."]
    #[doc = "@deprecated High-risk compatibility diagnostics; prefer structured observation."]
    exported ProviderRequestLogger =
        JsFn<(Arg<symbols::Record, ProviderRequestLogRecord>,), Either<Promise<Void>, Void>>;
}

literals! {
    internal inline ProviderResponseLogRecordType {
        ProviderResponse => "provider-response",
    }
}

record! {
    #[doc = "The provider's exact wire answer to one streamed call, observed once the"]
    #[doc = "stream ends (successfully, with an error, or aborted)."]
    #[doc = ""]
    #[doc = "The counterpart {@link ProviderRequestLogRecord} misses entirely: a trace"]
    #[doc = "that shows what went OUT but not what came BACK still leaves \"did the"]
    #[doc = "provider actually receive this the way I meant it\" unanswered from the"]
    #[doc = "response alone. `frames` is every decoded SSE event in arrival order,"]
    #[doc = "BEFORE this provider's own `translate()` reshapes them into the SDK's"]
    #[doc = "neutral `StreamChunk`s — this is the provider's own vocabulary"]
    #[doc = "(`response.output_text.delta`, `content_block_delta`, …), not a"]
    #[doc = "lossy summary of it."]
    exported named data ProviderResponseLogRecord {
        #[doc = "Version of this durable/debug record shape."]
        readonly schema_version: Int<1> => "schemaVersion";
        readonly r#type: ProviderResponseLogRecordType => "type";
        #[doc = "Same value as the matching {@link ProviderRequestLogRecord.id}."]
        readonly id: String => "id";
        readonly timestamp: String => "timestamp";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly status: f64 => "status";
        #[doc = "Response headers; redacted the same way as the request's."]
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        #[doc = "Every decoded SSE frame, in arrival order. May contain the full answer."]
        readonly frames: ReadonlyArray<SseEvent> => "frames";
    }
}

alias! {
    #[doc = "Optional observer for exact provider-wire responses."]
    exported ProviderResponseLogger =
        JsFn<(Arg<symbols::Record, ProviderResponseLogRecord>,), Either<Promise<Void>, Void>>;
}

record! {
    internal inline host PreparedWireBodyCachePreparedArgument1 {
        readonly value: Unknown => "value";
        readonly encoded: String => "encoded";
    }
}

record! {
    #[doc = "The serialized body of ONE prepared call, kept across repeated `stream()` calls."]
    #[doc = ""]
    #[doc = "This stays with the pipeline rather than moving into the transport: the transport"]
    #[doc = "issues one request and has no notion of a prepared call to cache against, and a"]
    #[doc = "cache that outlived a request would be a way for one call's body to reach another"]
    #[doc = "call's wire."]
    exported named host PreparedWireBodyCache {
        readonly rust: Obj => "rust";
        mutable value: Unknown => "value", "Option::is_none";
        mutable prepared: Promise<PreparedWireBodyCachePreparedArgument1> => "prepared", "Option::is_none";
    }
}

record! {
    #[doc = "The decoding bounds the SSE pipeline adds on top of the transport's."]
    exported named data ResolvedSseLimits {
        #[doc = "Maximum decoded SSE events accepted from one response."]
        readonly max_events: f64 => "maxEvents";
        #[doc = "Maximum characters accepted in one decoded SSE event."]
        readonly max_event_chars: f64 => "maxEventChars";
    }
}

publish! {
    emit_0
    imports []
    items [
        ProviderCatalogModel,
        HttpConnection,
        ProviderRequest,
        ProviderRequestLogRecord,
        ProviderRequestLogger,
        ProviderResponseLogRecord,
        ProviderResponseLogger,
        PreparedWireBodyCache,
        ResolvedSseLimits,
    ]
}

pub mod symbols {
    symbols! {
        Record => "record",
        TypeGenerateOptions => "GenerateOptions",
        TypeModelModality => "ModelModality",
        TypeModelReasoningInfo => "ModelReasoningInfo",
        TypeNativeToolName => "NativeToolName",
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeSseEvent => "SseEvent",
    }
}
