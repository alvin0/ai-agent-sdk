use super::super::super::*;

external! { data CredentialInput => TypeCredentialInput }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }
external! { host URL => TypeUrl }

record! {
    #[doc = "Native Decisions uses a bearer credential, supplied directly or by a credential source."]
    exported named host OpenAiDecisionAdapterOptions {
        readonly api_key: CredentialInput => "apiKey";
        #[doc = "API root, including /v1; defaults to https://api.openai.com/v1."]
        readonly base_url: Either<String, URL> => "baseUrl", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly safety_identifier: String => "safetyIdentifier", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        readonly retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
    }
}

record! {
    exported named host OpenAiDecisionPluginOptions
        extends [OpenAiDecisionAdapterOptions]
        flatten [base: OpenAiDecisionAdapterOptions] {
        readonly id: String => "id", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[CredentialInput], [RetryPolicyConfig]] from "@alvin0/ai-agent-sdk-core/provider";
    ]
    items [
        OpenAiDecisionAdapterOptions,
        OpenAiDecisionPluginOptions,
    ]
}

pub mod symbols {
    symbols! {
        TypeCredentialInput => "CredentialInput",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        TypeUrl => "URL",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
