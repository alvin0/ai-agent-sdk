use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::configurable_http_options::CredentialSource;
use super::super::provider_http::configurable_http_options::RequestContext;

external! { data AnthropicReasoningFormat => TypeAnthropicReasoningFormat }
external! { data CredentialInput => TypeCredentialInput }
external! { host HeaderContext => TypeHeaderContext }
external! { data ModelTarget => TypeModelTarget }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }
external! { data ThinkingBudgets => TypeThinkingBudgets }

alias! {
    #[doc = "How the API key is obtained."]
    exported AnthropicCredential = CredentialSource;
}

literals! {
    internal inline AnthropicAdapterOptionsThinking {
        Adaptive => "adaptive",
        Disabled => "disabled",
    }
}

literals! {
    internal inline AnthropicAdapterOptionsPromptCachingTtl {
        Value5m => "5m",
        Value1h => "1h",
    }
}

literals! {
    internal inline AnthropicAdapterOptionsAuthHeader {
        XApiKey => "x-api-key",
        Bearer => "bearer",
    }
}

record! {
    #[doc = "Options for {@link anthropicAdapter}."]
    exported named host AnthropicAdapterOptions {
        #[doc = "Injected API key or resolver. Universal packages never read environment variables."]
        mutable api_key: AnthropicCredential => "apiKey";
        #[doc = "Endpoint base; defaults to {@link ANTHROPIC_BASE_URL}."]
        mutable base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Name this endpoint uses in diagnostics and error messages. Defaults to"]
        #[doc = "`'Anthropic'`; set it to the real vendor name (e.g. `'Kimi'`) when pointing"]
        #[doc = "this provider at a compatible gateway, so a rejection names who rejected it."]
        mutable display_name: String => "displayName", "Option::is_none";
        #[doc = "Extra endpoint headers, captured once per operation. Reserved names and collisions fail."]
        mutable headers:
            Either<
                Readonly<Record<String, String>>,
                Paren<
                    JsFn<
                        (Arg<symbols::Ctx, HeaderContext>,),
                        Readonly<Record<String, String>>,
                    >,
                >,
            > => "headers", "Option::is_none";
        #[doc = "Permit cleartext HTTP explicitly for trusted local gateways."]
        mutable allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "Override the request path this protocol would otherwise pick (e.g. a gateway deployment path)."]
        mutable path: String => "path", "Option::is_none";
        #[doc = "Extra query-string parameters, or a resolver for them. Never for secrets."]
        mutable query:
            Either<
                Readonly<Record<String, String>>,
                Paren<JsFn<(), Readonly<Record<String, String>>>>,
            > => "query", "Option::is_none";
        #[doc = "Fields to deep-merge into the serialized body. The caller's value always"]
        #[doc = "wins, even over a field the SDK set. A `null` value deletes the field."]
        mutable body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
        #[doc = "Last-resort hook with full authority over the body, run after `body` is merged in."]
        mutable transform_request:
            JsFn<
                (
                    Arg<symbols::Body, Unknown>,
                    Arg<symbols::Ctx, RequestContext>,
                ),
                Unknown,
            > => "transformRequest", "Option::is_none";
        #[doc = "API version header; defaults to {@link ANTHROPIC_VERSION}."]
        mutable version: String => "version", "Option::is_none";
        #[doc = "Opt-in beta features, sent as `anthropic-beta`."]
        mutable beta: ReadonlyArray<String> => "beta", "Option::is_none";
        #[doc = "Advisory model catalog."]
        #[doc = ""]
        #[doc = "Empty by default: this package cannot know which model ids are current, and a"]
        #[doc = "stale built-in list would name retired models."]
        mutable models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        #[doc = "Which field carries reasoning effort. Defaults to `'output-config'`"]
        #[doc = "(current GA models): the caller's effort string reaches"]
        #[doc = "`output_config.effort` verbatim — pure pass-through, no SDK conversion."]
        #[doc = "Set `'thinking-budget'` for an older model or a gateway that only"]
        #[doc = "understands a token budget; then effort is converted via `thinkingBudgets`"]
        #[doc = "instead of being sent raw."]
        mutable reasoning_format: AnthropicReasoningFormat => "reasoningFormat", "Option::is_none";
        #[doc = "Effort id to thinking-token budget; only consulted under `reasoningFormat: 'thinking-budget'`."]
        mutable thinking_budgets: ThinkingBudgets => "thinkingBudgets", "Option::is_none";
        #[doc = "Extended-thinking mode, sent only when set. Independent of effort under"]
        #[doc = "`'output-config'` — omission leaves the model's own default thinking"]
        #[doc = "behavior alone rather than the SDK guessing one from the effort."]
        mutable thinking: AnthropicAdapterOptionsThinking => "thinking", "Option::is_none";
        #[doc = "Mark the stable prefix of every request (system prompt, tool"]
        #[doc = "definitions, every message but the newest) as a `cache_control`"]
        #[doc = "breakpoint, so a long conversation reads its own unchanged history back"]
        #[doc = "at a steep discount instead of paying to reprocess it on every turn."]
        #[doc = ""]
        #[doc = "Off by default: this is an Anthropic-specific extension, and a gateway"]
        #[doc = "behind this same adapter that speaks the Messages API but does not"]
        #[doc = "understand `cache_control` should not be asked to guess. If a live"]
        #[doc = "dispatch is ever rejected specifically for it, this adapter turns"]
        #[doc = "caching off for itself, permanently, and retries once without it — it"]
        #[doc = "never fails a call over an optimization the caller opted into."]
        mutable prompt_caching: bool => "promptCaching", "Option::is_none";
        #[doc = "Cache breakpoint lifetime. Defaults to this API's own default (5 minutes)."]
        mutable prompt_caching_ttl: AnthropicAdapterOptionsPromptCachingTtl => "promptCachingTtl", "Option::is_none";
        #[doc = "How the API key travels. Defaults to `'x-api-key'`, this API's own header."]
        mutable auth_header: AnthropicAdapterOptionsAuthHeader => "authHeader", "Option::is_none";
        #[doc = "Output cap when neither caller nor catalog names one."]
        #[doc = ""]
        #[doc = "This API REQUIRES `max_tokens`, so a default always has to exist."]
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Context capacity assumed for an uncatalogued model."]
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Idle bound while a stream read is outstanding."]
        mutable stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs", "Option::is_none";
        mutable request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        mutable max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        mutable max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        mutable max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        mutable max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        mutable max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        mutable max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        mutable request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "How this route's failures are classified as retryable. Classification"]
        #[doc = "only: nothing retries until the adapter is wrapped with `withRetry`."]
        mutable retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        #[doc = "Optional exact wire-request logger; credentials are redacted."]
        mutable request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        #[doc = "Optional exact wire-response logger, fired once a stream ends."]
        mutable response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
        mutable fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        AnthropicCredential,
        AnthropicAdapterOptions,
    ]
}

record! {
    exported named host AnthropicPluginOptions
        extends [AnthropicAdapterOptions]
        flatten [base: AnthropicAdapterOptions] {
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

literals! {
    internal inline AnthropicProviderOptionsBase1Argument2 {
        ApiKey => "apiKey",
    }
}

record! {
    exported named host AnthropicProviderOptions
        extends [Omit<AnthropicAdapterOptions, AnthropicProviderOptionsBase1Argument2>]
        flatten [base: Omit<AnthropicAdapterOptions, AnthropicProviderOptionsBase1Argument2>] {
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
        readonly api_key: CredentialInput => "apiKey";
        readonly id: String => "id", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        AnthropicPluginOptions,
        AnthropicProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        Body => "body",
        Ctx => "ctx",
        TypeAnthropicReasoningFormat => "AnthropicReasoningFormat",
        TypeCredentialInput => "CredentialInput",
        TypeHeaderContext => "HeaderContext",
        TypeModelTarget => "ModelTarget",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        TypeThinkingBudgets => "ThinkingBudgets",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
