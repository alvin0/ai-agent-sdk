use super::super::super::*;
use super::super::provider_copilot::catalog_types::CopilotEndpoint;
use super::super::provider_copilot::common_store_types::CopilotAuthStore;
use super::super::provider_copilot::common_store_types::CopilotCredentialStore;
use super::super::provider_copilot::dual_protocol::CopilotDialect;
use super::super::provider_copilot::exchange_types::CopilotTokenCache;
use super::super::provider_copilot::router::CopilotEndpointDecision;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;

external! { data CopilotEditorHeaders => TypeCopilotEditorHeaders }
external! { data ModelTarget => TypeModelTarget }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

record! {
    #[doc = "Everything a Copilot route can be configured with."]
    #[doc = ""]
    #[doc = "The `authStore` is REQUIRED and injected: paths, the filesystem and the"]
    #[doc = "environment belong to `Copilot_Node_Auth`, so a Universal package cannot supply"]
    #[doc = "a default here (Requirement 6.1). Every other field is optional, and an absent"]
    #[doc = "one is spread away rather than passed as `undefined` — see"]
    #[doc = "{@link copilotAdapter}."]
    exported named host CopilotProviderOptions {
        #[doc = "Where the credentials live: the compare-and-swap variant."]
        #[doc = ""]
        #[doc = "This is the main path. {@link copilotAdapter} also accepts the read/write"]
        #[doc = "variant through an overload; `copilotPlugin` does not, because transactional"]
        #[doc = "registration and a store with no revisions are a poor pair."]
        readonly auth_store: CopilotCredentialStore => "authStore";
        #[doc = "Endpoint base; defaults to `COPILOT_BASE_URL`."]
        readonly base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Permit a cleartext `http:` base URL."]
        #[doc = ""]
        #[doc = "Explicit opt-in rather than a lenient default, because every request to this"]
        #[doc = "surface carries a bearer token (Requirement 2.2)."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "Overrides for the two mandatory editor headers (Requirement 2.4)."]
        readonly editor_headers: CopilotEditorHeaders => "editorHeaders", "Option::is_none";
        #[doc = "Pin an endpoint for specific model ids, overriding the router (Requirement 9.6)."]
        readonly endpoint_overrides:
            Readonly<Record<String, CopilotEndpoint>> => "endpointOverrides", "Option::is_none";
        #[doc = "Extra model-id prefixes treated as `/responses`-capable when the catalog says"]
        #[doc = "nothing."]
        #[doc = ""]
        #[doc = "ADDS to `COPILOT_RESPONSES_MODEL_PREFIXES`; it cannot replace it, so an"]
        #[doc = "override never silently drops a prefix this package ships."]
        readonly responses_model_prefixes: ReadonlyArray<String> => "responsesModelPrefixes", "Option::is_none";
        #[doc = "Synchronous, best-effort observer of every endpoint decision (Requirement 9.8)."]
        readonly on_endpoint_decision:
            JsFn<(Arg<symbols::Decision, CopilotEndpointDecision>,), Void> => "onEndpointDecision", "Option::is_none";
        #[doc = "A token cache shared with other routes."]
        #[doc = ""]
        #[doc = "Pass one cache to several routes backed by the SAME credential and they"]
        #[doc = "exchange once between them instead of once each."]
        readonly token_cache: CopilotTokenCache => "tokenCache", "Option::is_none";
        #[doc = "Exchange this long before the API token expires."]
        readonly exchange_margin_ms: f64 => "exchangeMarginMs", "Option::is_none";
        #[doc = "GitHub API base, where the token exchange lives; pinned as its own origin."]
        readonly github_api_base_url: String => "githubApiBaseUrl", "Option::is_none";
        #[doc = "The model catalog."]
        #[doc = ""]
        #[doc = "Left undefined, the adapter DISCOVERS it: which models an account may call"]
        #[doc = "depends on its plan, its organisation policy and the editor identity the"]
        #[doc = "request presents, so no hardcoded list is right for two accounts at once"]
        #[doc = "(Requirement 8.1)."]
        readonly models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        #[doc = "Maximum raw catalog bytes."]
        readonly max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        #[doc = "Maximum catalog entries; more than this is a malformed catalog, not a truncated one."]
        readonly max_catalog_models: f64 => "maxCatalogModels", "Option::is_none";
        #[doc = "Maximum catalog response chunks."]
        readonly max_catalog_chunks: f64 => "maxCatalogChunks", "Option::is_none";
        #[doc = "Catalog request deadline."]
        readonly catalog_timeout_ms: f64 => "catalogTimeoutMs", "Option::is_none";
        #[doc = "How long a discovered catalog stays fresh."]
        readonly catalog_ttl_ms: f64 => "catalogTtlMs", "Option::is_none";
        #[doc = "How long a stale catalog may still be served while a refresh runs."]
        readonly catalog_stale_ttl_ms: f64 => "catalogStaleTtlMs", "Option::is_none";
        #[doc = "How long to wait before retrying discovery after it failed."]
        readonly catalog_failure_backoff_ms: f64 => "catalogFailureBackoffMs", "Option::is_none";
        #[doc = "Dialect overrides, merged shallowly over `COPILOT_DEFAULT_DIALECT`."]
        readonly dialect: Partial<CopilotDialect> => "dialect", "Option::is_none";
        #[doc = "Output cap when neither caller nor catalog names one."]
        readonly default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Context capacity assumed for an uncatalogued model."]
        readonly default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Idle bound while a stream read is outstanding."]
        readonly stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs", "Option::is_none";
        #[doc = "Deadline for one request."]
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        #[doc = "Maximum serialized request bytes."]
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        #[doc = "Maximum response bytes."]
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Maximum response chunks."]
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        #[doc = "Maximum SSE events in one stream."]
        readonly max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        #[doc = "Maximum characters in one SSE event."]
        readonly max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        #[doc = "Maximum bytes read from a non-success response (Requirement 13.6)."]
        readonly max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        #[doc = "Deadline granted to {@link requestLogger} before the request proceeds anyway."]
        readonly request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "How this route's failures are classified as retryable. Classification"]
        #[doc = "only: nothing retries until the adapter is wrapped with `withRetry`."]
        readonly retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        #[doc = "Exact wire-request observer."]
        #[doc = ""]
        #[doc = "BEST-EFFORT: credentials are redacted by the transport, the logger's deadline"]
        #[doc = "is `requestLoggerTimeoutMs`, and a logger that overruns or throws does not"]
        #[doc = "stop the request (Requirement 14.5)."]
        readonly request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        #[doc = "Exact wire-response observer, fired once a stream ends."]
        #[doc = ""]
        #[doc = "BEST-EFFORT, same contract as {@link requestLogger}: a logger that"]
        #[doc = "overruns or throws does not affect the request it describes."]
        readonly response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
        #[doc = "HTTP implementation, for tests and non-browser runtimes."]
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "Registry id; defaults to {@link COPILOT_ROUTE_ID}."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Routes the plugin installs; defaults to `[id]`."]
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
        #[doc = "Default model; a string form requires exactly one route (Requirement 7.5)."]
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
    }
}

literals! {
    internal inline CopilotLegacyProviderOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

record! {
    #[doc = "The same options against the read/write store variant."]
    #[doc = ""]
    #[doc = "Kept for symmetry with `provider-codex` and with the two store contracts"]
    #[doc = "(Requirement 7.3). It has no revisions, so a commit cannot be"]
    #[doc = "compare-and-swapped — which costs nothing here, since nothing on the Copilot"]
    #[doc = "credential path writes."]
    exported named host CopilotLegacyProviderOptions
        extends [Omit<CopilotProviderOptions, CopilotLegacyProviderOptionsBase1Argument2>]
        flatten [base: Omit<CopilotProviderOptions, CopilotLegacyProviderOptionsBase1Argument2>] {
        readonly auth_store: CopilotAuthStore => "authStore";
    }
}

alias! {
    #[doc = "Plugin options; the CAS store variant only."]
    exported CopilotPluginOptions = CopilotProviderOptions;
}

publish! {
    emit_0
    imports []
    items [
        CopilotProviderOptions,
        CopilotLegacyProviderOptions,
        CopilotPluginOptions,
    ]
}

pub mod symbols {
    symbols! {
        Decision => "decision",
        TypeCopilotEditorHeaders => "CopilotEditorHeaders",
        TypeModelTarget => "ModelTarget",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
