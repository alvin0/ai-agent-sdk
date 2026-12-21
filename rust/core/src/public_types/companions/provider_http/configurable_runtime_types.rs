use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::protocol_runtime_types::HttpAuthResolveOptions;
use super::super::provider_http::protocol_runtime_types::RuntimeWireProtocol;

external! { data CredentialInput => TypeCredentialInput }
external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }
external! { host URL => TypeUrl }

alias! {
    exported RuntimeCredentialSource = CredentialInput;
}

literals! {
    internal inline RuntimeAuthSchemeObjectKind {
        None => "none",
    }
}

record! {
    internal inline host RuntimeAuthSchemeObject {
        readonly kind: RuntimeAuthSchemeObjectKind => "kind";
    }
}

literals! {
    internal inline RuntimeAuthSchemeObject2Kind {
        Bearer => "bearer",
    }
}

record! {
    internal inline host RuntimeAuthSchemeObject2 {
        readonly kind: RuntimeAuthSchemeObject2Kind => "kind";
        readonly token: RuntimeCredentialSource => "token";
        readonly label: String => "label", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAuthSchemeObject3Kind {
        Header => "header",
    }
}

record! {
    internal inline host RuntimeAuthSchemeObject3 {
        readonly kind: RuntimeAuthSchemeObject3Kind => "kind";
        readonly name: String => "name";
        readonly value: RuntimeCredentialSource => "value";
        readonly label: String => "label", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAuthSchemeObject4Kind {
        Dynamic => "dynamic",
    }
}

record! {
    internal inline host RuntimeAuthSchemeObject4 {
        readonly kind: RuntimeAuthSchemeObject4Kind => "kind";
        readonly resolve:
            JsFn<
                (Arg<symbols::Options, HttpAuthResolveOptions>,),
                Either<Readonly<Record<String, String>>, Promise<Readonly<Record<String, String>>>>,
            > => "resolve";
    }
}

literals! {
    internal inline RuntimeAuthSchemeObject5Kind {
        Query => "query",
    }
}

record! {
    internal inline host RuntimeAuthSchemeObject5 {
        readonly kind: RuntimeAuthSchemeObject5Kind => "kind";
        readonly name: String => "name";
        readonly value: RuntimeCredentialSource => "value";
        readonly label: String => "label", "Option::is_none";
    }
}

union! {
    exported named host RuntimeAuthScheme {
        Object(RuntimeAuthSchemeObject),
        Object2(RuntimeAuthSchemeObject2),
        Object3(RuntimeAuthSchemeObject3),
        Object4(RuntimeAuthSchemeObject4),
        Object5(RuntimeAuthSchemeObject5),
    }
}

record! {
    exported named host RuntimeModelDiscoveryContext {
        readonly provider: String => "provider";
        readonly base_url: URL => "baseUrl";
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly signal: AbortSignal => "signal";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeHttpProviderOptionsHeadersSecondCtx {
        mutable provider: String => "provider";
        mutable agent_id: String => "agentId", "Option::is_none";
        mutable signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeHttpProviderOptionsTransformRequestCtx {
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly agent_id: String => "agentId", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    exported named host RuntimeHttpProviderOptions<Dialect : Obj> {
        readonly display_name: String => "displayName";
        readonly protocol: RuntimeWireProtocol<Dialect> => "protocol";
        readonly base_url: Either<String, URL> => "baseUrl";
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "How to authenticate. An array resolves every scheme and unions their"]
        #[doc = "headers — a gateway key alongside an upstream key, for instance."]
        readonly auth: Either<RuntimeAuthScheme, ReadonlyArray<RuntimeAuthScheme>> => "auth";
        readonly models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        readonly dialect: Partial<Dialect> => "dialect", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "Extra static headers, or a resolver receiving `{ provider, agentId?, signal? }`."]
        readonly headers:
            Either<
                Readonly<Record<String, String>>,
                Paren<
                    JsFn<
                        (
                            Arg<
                                symbols::Ctx,
                                RuntimeHttpProviderOptionsHeadersSecondCtx,
                            >,
                        ),
                        Readonly<Record<String, String>>,
                    >,
                >,
            > => "headers", "Option::is_none";
        #[doc = "Override the request path every protocol would otherwise pick for itself."]
        readonly path: String => "path", "Option::is_none";
        #[doc = "Extra query-string parameters, or a resolver for them. Never for secrets."]
        readonly query:
            Either<
                Readonly<Record<String, String>>,
                Paren<JsFn<(), Readonly<Record<String, String>>>>,
            > => "query", "Option::is_none";
        #[doc = "Fields to deep-merge into the serialized body, route-wide. The caller's"]
        #[doc = "value always wins, even over a field the SDK set. A `null` value deletes"]
        #[doc = "the field."]
        readonly body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
        #[doc = "Last-resort hook with full authority over the body, run after `body` is merged in."]
        readonly transform_request:
            JsFn<
                (
                    Arg<symbols::Body, Unknown>,
                    Arg<
                        symbols::Ctx,
                        RuntimeHttpProviderOptionsTransformRequestCtx,
                    >,
                ),
                Unknown,
            > => "transformRequest", "Option::is_none";
        readonly discover_models:
            JsFn<
                (Arg<symbols::Context, RuntimeModelDiscoveryContext>,),
                Promise<ReadonlyArray<ProviderCatalogModel>>,
            > => "discoverModels", "Option::is_none";
        readonly catalog_ttl_ms: f64 => "catalogTtlMs", "Option::is_none";
        readonly catalog_stale_ttl_ms: f64 => "catalogStaleTtlMs", "Option::is_none";
        readonly catalog_failure_backoff_ms: f64 => "catalogFailureBackoffMs", "Option::is_none";
        readonly max_catalog_models: f64 => "maxCatalogModels", "Option::is_none";
        readonly max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        readonly describe_model:
            JsFn<
                (
                    Arg<symbols::Info, ResolvedModelInfo>,
                    Arg<symbols::DialectValue, Dialect>,
                ),
                ResolvedModelInfo,
            > => "describeModel", "Option::is_none";
        readonly default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        readonly default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        readonly stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs", "Option::is_none";
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        readonly max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        readonly max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        readonly max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        readonly request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        readonly retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        readonly error_code:
            JsFn<
                (Arg<symbols::Status, f64>, Arg<symbols::Detail, String>),
                Either<String, Undefined>,
            > => "errorCode", "Option::is_none";
        readonly base_headers: Readonly<Record<String, String>> => "baseHeaders", "Option::is_none";
        readonly request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        readonly response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [
            [CredentialInput],
            [ModelInvocationContext],
            [ResolvedModelInfo],
            [RetryPolicyConfig],
        ] from "@alvin0/ai-agent-sdk-core/provider";
        type_only [
            [ProviderCatalogModel],
            [ProviderRequestLogger],
            [ProviderResponseLogger],
        ] from "../base/http-adapter.ts";
        type_only [[HttpAuthResolveOptions], [RuntimeWireProtocol]] from "../protocol/runtime-types.ts";
    ]
    items [
        RuntimeCredentialSource,
        RuntimeAuthScheme,
        RuntimeModelDiscoveryContext,
        RuntimeHttpProviderOptions<Parameter<symbols::Dialect>>,
    ]
}

pub mod symbols {
    symbols! {
        Body => "body",
        Context => "context",
        Ctx => "ctx",
        Detail => "detail",
        Dialect => "Dialect",
        DialectValue => "dialect",
        Info => "info",
        Options => "options",
        Status => "status",
        TypeCredentialInput => "CredentialInput",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        TypeUrl => "URL",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
