use super::super::super::*;
use super::super::provider_http::transport_embedding_connection::EmbeddingCatalogModel;

external! { data CredentialInput => TypeCredentialInput }
external! { data ModelTarget => TypeModelTarget }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

record! {
    #[doc = "Configuration for {@link geminiEmbeddingAdapter} and {@link geminiEmbeddingPlugin}."]
    exported named host GeminiEmbeddingProviderOptions {
        #[doc = "Injected key or credential source; universal packages never read the environment."]
        readonly api_key: CredentialInput => "apiKey";
        #[doc = "Extra endpoint headers, captured once per logical call; reserved names fail."]
        readonly headers:
            Either<
                Readonly<Record<String, String>>,
                Paren<JsFn<(), Readonly<Record<String, String>>>>,
            > => "headers", "Option::is_none";
        #[doc = "Endpoint base; defaults to {@link GEMINI_EMBEDDING_BASE_URL}."]
        readonly base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Plugin id; defaults to `'gemini-embedding'`."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Routes the plugin claims; defaults to `[id]`."]
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
        #[doc = "Default model for the claimed route."]
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
        #[doc = "Declared embedding catalog; defaults to {@link GEMINI_EMBEDDING_MODELS}."]
        readonly models: ReadonlyArray<EmbeddingCatalogModel> => "models", "Option::is_none";
        #[doc = "Permit cleartext HTTP explicitly, for a trusted local endpoint only."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        readonly max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        readonly request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        readonly retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        mixed [[type RetryPolicyConfig]] from "@alvin0/ai-agent-sdk-core";
        mixed [[type CredentialInput], [type ModelTarget]] from "@alvin0/ai-agent-sdk-core/provider";
        mixed [[type EmbeddingCatalogModel]] from "@alvin0/ai-agent-sdk-provider-http";
    ]
    items [
        GeminiEmbeddingProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeCredentialInput => "CredentialInput",
        TypeModelTarget => "ModelTarget",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
