use super::super::super::*;
use super::super::provider_http::transport_embedding_connection::EmbeddingCatalogModel;

external! { data CredentialInput => TypeCredentialInput }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

record! {
    #[doc = "Options for {@link openAiEmbeddingAdapter} and {@link openAiEmbeddingPlugin}."]
    exported named host OpenAiEmbeddingProviderOptions {
        #[doc = "Injected API key or credential source; universal packages never read the environment."]
        readonly api_key: CredentialInput => "apiKey";
        #[doc = "Extra endpoint headers, captured once per logical call; reserved names fail."]
        readonly headers:
            Either<
                Readonly<Record<String, String>>,
                Paren<JsFn<(), Readonly<Record<String, String>>>>,
            > => "headers", "Option::is_none";
        #[doc = "Endpoint base; defaults to {@link OPENAI_BASE_URL}."]
        #[doc = ""]
        #[doc = "Point this at a self-hosted OpenAI-compatible endpoint. Declare that"]
        #[doc = "endpoint's models through {@link models}: the compatibility claim is the"]
        #[doc = "configuration's, not this adapter's (Requirement 15.3)."]
        readonly base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Organization to bill, when the key belongs to several."]
        readonly organization: String => "organization", "Option::is_none";
        #[doc = "Project to attribute usage to."]
        readonly project: String => "project", "Option::is_none";
        #[doc = "Plugin id; also the default route. Defaults to `'openai'`."]
        readonly id: String => "id", "Option::is_none";
        #[doc = "Registry routes the plugin claims. Defaults to `[id]`."]
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
        #[doc = "Advisory embedding catalog."]
        #[doc = ""]
        #[doc = "Empty by default, for the same reason the generation adapter ships no model"]
        #[doc = "list: a stale built-in catalog would name retired models. A declared entry is"]
        #[doc = "what makes `dimensions` reachable on the wire and what states the embedding"]
        #[doc = "space, so a route that cares about either declares its models."]
        readonly models: ReadonlyArray<EmbeddingCatalogModel> => "models", "Option::is_none";
        #[doc = "Permit cleartext HTTP explicitly, for trusted local endpoints only."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        readonly max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        readonly request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "Retry policy this route owns."]
        readonly retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        mixed [[type RetryPolicyConfig]] from "@alvin0/ai-agent-sdk-core";
        mixed [[type CredentialInput]] from "@alvin0/ai-agent-sdk-core/provider";
        mixed [[type EmbeddingCatalogModel]] from "@alvin0/ai-agent-sdk-provider-http";
    ]
    items [
        OpenAiEmbeddingProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeCredentialInput => "CredentialInput",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
