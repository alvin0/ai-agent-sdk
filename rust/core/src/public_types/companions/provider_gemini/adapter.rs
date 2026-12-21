use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::configurable_http_options::CredentialSource;
use super::super::provider_http::configurable_http_options::RequestContext;

external! { data CredentialInput => TypeCredentialInput }
external! { host HeaderContext => TypeHeaderContext }
external! { data ModelTarget => TypeModelTarget }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

alias! {
    exported GeminiCredential = CredentialSource;
}

literals! {
    internal inline GeminiAdapterOptionsAuthHeader {
        XGoogApiKey => "x-goog-api-key",
        Bearer => "bearer",
    }
}

record! {
    exported named host GeminiAdapterOptions {
        #[doc = "Injected API key or resolver. Universal packages never read environment variables."]
        mutable api_key: GeminiCredential => "apiKey";
        #[doc = "Endpoint base; defaults to {@link GEMINI_BASE_URL}."]
        mutable base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Name this endpoint uses in diagnostics and error messages. Defaults to"]
        #[doc = "`'Gemini'`; set it to the real vendor name when pointing this provider at a"]
        #[doc = "compatible gateway, so a rejection names who rejected it."]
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
        #[doc = "Advisory catalog; built-in context policies do not advertise model availability."]
        mutable models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        #[doc = "Whether Google may retain interactions. Defaults to false."]
        #[doc = ""]
        #[doc = "This is not a prompt-cache switch: Interactions performs implicit prefix"]
        #[doc = "caching automatically for supported models and exposes no cache-key field."]
        mutable store: bool => "store", "Option::is_none";
        #[doc = "How the API key travels. Defaults to `'x-goog-api-key'`, this API's own"]
        #[doc = "header — but a gateway sitting in front of it may expect Bearer instead."]
        mutable auth_header: GeminiAdapterOptionsAuthHeader => "authHeader", "Option::is_none";
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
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
        mutable request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        mutable response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
        mutable fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        GeminiCredential,
        GeminiAdapterOptions,
    ]
}

record! {
    exported named host GeminiPluginOptions
        extends [GeminiAdapterOptions]
        flatten [base: GeminiAdapterOptions] {
        #[doc = "Registry routes installed by the plugin. Defaults to `['gemini']`."]
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

literals! {
    internal inline GeminiProviderOptionsBase1Argument2 {
        ApiKey => "apiKey",
    }
}

record! {
    exported named host GeminiProviderOptions
        extends [Omit<GeminiAdapterOptions, GeminiProviderOptionsBase1Argument2>]
        flatten [base: Omit<GeminiAdapterOptions, GeminiProviderOptionsBase1Argument2>] {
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
        GeminiPluginOptions,
        GeminiProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        Body => "body",
        Ctx => "ctx",
        TypeCredentialInput => "CredentialInput",
        TypeHeaderContext => "HeaderContext",
        TypeModelTarget => "ModelTarget",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
