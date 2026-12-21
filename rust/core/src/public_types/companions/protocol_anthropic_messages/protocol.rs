use super::super::super::*;
use super::super::protocol_anthropic_messages::contract::ProtocolRequest;
use super::super::protocol_anthropic_messages::contract::ProtocolSseEvent;
use super::super::protocol_anthropic_messages::contract::ProtocolStreamChunk;

external! { data AnthropicReasoningFormat => TypeAnthropicReasoningFormat }
external! { data ModelTarget => TypeModelTarget }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data ThinkingBudgets => TypeThinkingBudgets }

literals! {
    internal inline AnthropicDialectThinking {
        Adaptive => "adaptive",
        Disabled => "disabled",
    }
}

literals! {
    internal inline AnthropicDialectPromptCachingTtl {
        Value5m => "5m",
        Value1h => "1h",
    }
}

record! {
    #[doc = "Per-endpoint knobs of the Messages protocol."]
    exported named data AnthropicDialect {
        #[doc = "Which field carries reasoning effort. `'output-config'` (default) is pure"]
        #[doc = "pass-through — the caller's effort string reaches `output_config.effort`"]
        #[doc = "unchanged, current GA behavior. `'thinking-budget'` is for an older model"]
        #[doc = "or a gateway that only understands a token budget: the SDK converts effort"]
        #[doc = "to `thinking.budget_tokens` using `budgets` instead of sending it raw."]
        readonly reasoning_format: AnthropicReasoningFormat => "reasoningFormat";
        #[doc = "Effort id to thinking-token budget; only consulted under `'thinking-budget'`."]
        readonly budgets: ThinkingBudgets => "budgets";
        #[doc = "Extended-thinking mode, sent only when set. Independent of effort under"]
        #[doc = "`'output-config'` — omission leaves the model's own default thinking"]
        #[doc = "behavior alone rather than the SDK guessing one."]
        readonly thinking: AnthropicDialectThinking => "thinking", "Option::is_none";
        #[doc = "`anthropic-version` header value."]
        readonly version: String => "version";
        #[doc = "Opt-in beta features, sent as `anthropic-beta`."]
        readonly beta: ReadonlyArray<String> => "beta";
        #[doc = "Marks the stable prefix (system, tools, everything but the newest"]
        #[doc = "message) as a cache breakpoint. See `AnthropicSerializeOptions`'s doc"]
        #[doc = "comment in `serialize.ts` for why, and off by default for the same"]
        #[doc = "\"not every gateway understands this\" reason `reasoningFormat` is opt-in."]
        readonly prompt_caching: bool => "promptCaching";
        #[doc = "Cache breakpoint lifetime; unset defers to this API's own default."]
        readonly prompt_caching_ttl: AnthropicDialectPromptCachingTtl => "promptCachingTtl", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeProtocolRequestConnection {
        readonly base_url: String => "baseUrl";
        readonly headers: Readonly<Record<String, String>> => "headers";
    }
}

record! {
    internal named host RuntimeProtocolRequest
        extends [ProtocolRequest]
        flatten [base: ProtocolRequest] {
        readonly model: ResolvedModelInfo => "model";
        readonly connection: RuntimeProtocolRequestConnection => "connection";
    }
}

literals! {
    internal inline AnthropicMessagesProtocolDefinitionKind {
        HttpWireProtocol => "http-wire-protocol",
    }
}

record! {
    #[doc = "Marker-based runtime view, kept structurally independent from provider-http."]
    exported named host AnthropicMessagesProtocolDefinition {
        readonly kind: AnthropicMessagesProtocolDefinitionKind => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly default_dialect: AnthropicDialect => "defaultDialect";
        readonly example_model: ModelTarget => "exampleModel", "Option::is_none";
        readonly endpoint_path:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, AnthropicDialect>,
                ),
                String,
            > => "endpointPath";
        readonly protocol_headers:
            JsFn<
                (Arg<symbols::Dialect, AnthropicDialect>,),
                Readonly<Record<String, String>>,
            > => "protocolHeaders", "Option::is_none";
        readonly serialize:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, AnthropicDialect>,
                ),
                Readonly<Record<String, Unknown>>,
            > => "serialize";
        readonly translate:
            JsFn<
                (
                    Arg<symbols::Events, AsyncIterable<ProtocolSseEvent>>,
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::DisplayName, String>,
                ),
                AsyncGenerator<ProtocolStreamChunk>,
            > => "translate";
    }
}

publish! {
    emit_0
    imports []
    items [
        AnthropicDialect,
        RuntimeProtocolRequest,
        AnthropicMessagesProtocolDefinition,
    ]
}

publish_exports! {
    emit_1 named [
        [ThinkingBudgets],
    ]
}

pub mod symbols {
    symbols! {
        Dialect => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
        TypeAnthropicReasoningFormat => "AnthropicReasoningFormat",
        TypeModelTarget => "ModelTarget",
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeThinkingBudgets => "ThinkingBudgets",
    }
}
