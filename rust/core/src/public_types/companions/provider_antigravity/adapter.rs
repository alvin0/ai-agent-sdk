use super::super::super::*;
use super::super::provider_antigravity::types::AntigravityCredentialStore;
use super::super::provider_antigravity::types::AntigravityOAuthOptions;
use super::super::provider_http::base_http_types::HttpConnection;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequest;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::configurable_runtime_types::RuntimeHttpProviderOptions;

external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data ModelTarget => TypeModelTarget }

literals! {
    internal inline TransportOptionsShapeArgument2 {
        DefaultMaxTokens => "defaultMaxTokens",
        DefaultContextWindow => "defaultContextWindow",
        StreamIdleTimeoutMs => "streamIdleTimeoutMs",
        RequestTimeoutMs => "requestTimeoutMs",
        MaxRequestBytes => "maxRequestBytes",
        MaxResponseBytes => "maxResponseBytes",
        MaxResponseChunks => "maxResponseChunks",
        MaxSseEvents => "maxSseEvents",
        MaxSseEventChars => "maxSseEventChars",
        MaxErrorBodyBytes => "maxErrorBodyBytes",
        RequestLoggerTimeoutMs => "requestLoggerTimeoutMs",
        RequestLogger => "requestLogger",
        ResponseLogger => "responseLogger",
    }
}

alias! {
    internal TransportOptions = Pick<RuntimeHttpProviderOptions<Obj>, TransportOptionsShapeArgument2>;
}

record! {
    exported named host AntigravityProviderOptions
        extends [AntigravityOAuthOptions, TransportOptions]
        flatten [base: AntigravityOAuthOptions, base2: TransportOptions] {
        readonly auth_store: AntigravityCredentialStore => "authStore";
        #[doc = "Advisory catalog override. Omit to discover models available to this account."]
        readonly models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
    }
}

record! {
    exported named host AntigravityPluginOptions
        extends [AntigravityProviderOptions]
        flatten [base: AntigravityProviderOptions] {
        readonly id: String => "id", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
    }
}

record! {
    internal named host AntigravityConnection
        extends [HttpConnection]
        flatten [base: HttpConnection] {
        readonly project_id: String => "projectId";
        readonly session_id: String => "sessionId";
    }
}

publish! {
    emit_0
    imports []
    items [
        TransportOptions,
        AntigravityProviderOptions,
        AntigravityPluginOptions,
        AntigravityConnection,
    ]
}

record! {
    internal named host BoundAdapter {
        method connect:
            JsFn<
                (
                    Arg<symbols::Provider, String>,
                    OptArg<symbols::Signal, AbortSignal>,
                    OptArg<symbols::Context, ModelInvocationContext>,
                    OptArg<symbols::Model, String>,
                ),
                Promise<AntigravityConnection>,
            > => "connect";
        method build_body: JsFn<(Arg<symbols::Request, ProviderRequest>,), Unknown> => "buildBody";
        mutable request: ProviderRequestLogger => "request";
        mutable response: Either<ProviderResponseLogger, Undefined> => "response";
    }
}

publish! {
    emit_1
    imports []
    items [
        BoundAdapter,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Model => "model",
        Provider => "provider",
        Request => "request",
        Signal => "signal",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeModelTarget => "ModelTarget",
    }
}
