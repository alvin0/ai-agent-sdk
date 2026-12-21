use super::super::super::*;
use super::super::provider_codex::common_store_types::CodexAuthStore;
use super::super::provider_codex::common_store_types::CodexCredentialStore;
use super::super::provider_codex::oauth_types::CodexOAuthOptions;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;

external! { data ModelTarget => TypeModelTarget }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

record! {
    internal inline data WireCatalogModelSupportedReasoningLevelsArgument1 {
        mutable effort: String => "effort", "Option::is_none";
        mutable description: String => "description", "Option::is_none";
    }
}

record! {
    #[doc = "One entry of the `/models` response."]
    exported named data WireCatalogModel {
        mutable slug: String => "slug", "Option::is_none";
        mutable display_name: String => "display_name", "Option::is_none";
        mutable description: String => "description", "Option::is_none";
        mutable input_modalities: Vec<String> => "input_modalities", "Option::is_none";
        mutable output_modalities: Vec<String> => "output_modalities", "Option::is_none";
        mutable context_window: f64 => "context_window", "Option::is_none";
        mutable max_context_window: f64 => "max_context_window", "Option::is_none";
        mutable default_reasoning_level: String => "default_reasoning_level", "Option::is_none";
        mutable supported_reasoning_levels:
            Array<
                WireCatalogModelSupportedReasoningLevelsArgument1,
            > => "supported_reasoning_levels", "Option::is_none";
    }
}

record! {
    #[doc = "Options for {@link codexAdapter}."]
    exported named host CodexAdapterOptions {
        #[doc = "Where the credentials live."]
        #[doc = ""]
        #[doc = "Required injection. Filesystem/env defaults belong to the Node auth wrapper."]
        mutable auth_store: CodexAuthStore => "authStore";
        #[doc = "Endpoint base; defaults to {@link CODEX_BASE_URL}."]
        mutable base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Client identifier; defaults to {@link CODEX_ORIGINATOR}."]
        mutable originator: String => "originator", "Option::is_none";
        #[doc = "Model catalog."]
        #[doc = ""]
        #[doc = "Left undefined, the adapter DISCOVERS it from the endpoint, which is the right"]
        #[doc = "default here: the available models depend on the account's plan and on"]
        #[doc = "{@link CODEX_CLIENT_VERSION}, so no hardcoded list could be correct for"]
        #[doc = "everyone. Discovery also supplies `input_modalities`, without which every model"]
        #[doc = "would be assumed text-only and image input silently stripped."]
        #[doc = ""]
        #[doc = "One known gap: discovery currently reports only `text` and `image`, even for"]
        #[doc = "models that do accept PDF input. Since an omitted modality is read as a"]
        #[doc = "negative claim, document input is projected to text unless you override the"]
        #[doc = "entry here with `inputModalities: ['text', 'image', 'document']`."]
        mutable models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        #[doc = "Client version used for catalog discovery; defaults to {@link CODEX_CLIENT_VERSION}."]
        mutable client_version: String => "clientVersion", "Option::is_none";
        #[doc = "Maximum raw model-catalog response bytes. Defaults to 4 MiB."]
        mutable max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        #[doc = "Maximum model entries accepted from discovery. Defaults to 2,048."]
        mutable max_catalog_models: f64 => "maxCatalogModels", "Option::is_none";
        #[doc = "Maximum response chunks accepted during discovery. Defaults to 10,000."]
        mutable max_catalog_chunks: f64 => "maxCatalogChunks", "Option::is_none";
        #[doc = "Model-catalog request deadline. Defaults to 30 seconds."]
        mutable catalog_timeout_ms: f64 => "catalogTimeoutMs", "Option::is_none";
        mutable catalog_ttl_ms: f64 => "catalogTtlMs", "Option::is_none";
        mutable catalog_stale_ttl_ms: f64 => "catalogStaleTtlMs", "Option::is_none";
        mutable catalog_failure_backoff_ms: f64 => "catalogFailureBackoffMs", "Option::is_none";
        #[doc = "Output cap when neither caller nor catalog names one."]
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
        #[doc = "Optional exact wire-request logger; credentials/account ids are redacted."]
        mutable request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        #[doc = "Optional exact wire-response logger, fired once a stream ends."]
        mutable response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
        #[doc = "Issuer and client id overrides for token refresh."]
        mutable oauth: CodexOAuthOptions => "oauth", "Option::is_none";
        #[doc = "Stable key letting the provider reuse a cached prompt prefix across turns."]
        #[doc = ""]
        #[doc = "Defaults to one id captured by the adapter/provider-plugin instance. Every"]
        #[doc = "conversation routed through that same instance shares the key. Use separate"]
        #[doc = "plugin instances (and routes) when cache identity must be isolated; this is"]
        #[doc = "not a conversation- or tenant-scoped setting."]
        mutable prompt_cache_key: String => "promptCacheKey", "Option::is_none";
        mutable fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

literals! {
    internal inline CodexRevisionedAdapterOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CodexRevisionedAdapterOptions
        extends [Omit<CodexAdapterOptions, CodexRevisionedAdapterOptionsBase1Argument2>]
        flatten [base: Omit<CodexAdapterOptions, CodexRevisionedAdapterOptionsBase1Argument2>] {
        readonly auth_store: CodexCredentialStore => "authStore";
    }
}

record! {
    exported named host CodexPluginOptions
        extends [CodexAdapterOptions]
        flatten [base: CodexAdapterOptions] {
        #[doc = "Registry routes installed by the plugin. Defaults to `['codex']`."]
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

record! {
    exported named host CodexProviderOptions
        extends [CodexRevisionedAdapterOptions]
        flatten [base: CodexRevisionedAdapterOptions] {
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
        readonly id: String => "id", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        WireCatalogModel,
        CodexAdapterOptions,
        CodexRevisionedAdapterOptions,
        CodexPluginOptions,
        CodexProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeModelTarget => "ModelTarget",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
