use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::protocol_protocol::WireProtocol;

external! { host HeaderContext => TypeHeaderContext }
external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

union! {
    #[doc = "A credential, either literal or resolved per operation."]
    exported named host CredentialSource {
        String(String),
        Callback(Paren<JsFn<
            (OptArg<symbols::Signal, AbortSignal>, OptArg<symbols::Context, ModelInvocationContext>),
            Either<String, Promise<String>>,
        >>),
    }
}

literals! {
    internal inline AuthSchemeObjectKind {
        None => "none",
    }
}

record! {
    #[doc = "Unauthenticated — a local server, or an endpoint behind a network boundary."]
    internal inline host AuthSchemeObject {
        mutable kind: AuthSchemeObjectKind => "kind";
    }
}

type_docs! {
    AuthSchemeObjectDocs,
    "Unauthenticated — a local server, or an endpoint behind a network boundary.",
}

literals! {
    internal inline AuthSchemeObject2Kind {
        Bearer => "bearer",
    }
}

record! {
    #[doc = "`authorization: Bearer <token>`."]
    internal inline host AuthSchemeObject2 {
        mutable kind: AuthSchemeObject2Kind => "kind";
        mutable token: CredentialSource => "token";
        mutable label: String => "label", "Option::is_none";
    }
}

type_docs! {
    AuthSchemeObject2Docs,
    "`authorization: Bearer <token>`.",
}

literals! {
    internal inline AuthSchemeObject3Kind {
        Header => "header",
    }
}

record! {
    #[doc = "A named header, e.g. `x-api-key`."]
    internal inline host AuthSchemeObject3 {
        mutable kind: AuthSchemeObject3Kind => "kind";
        mutable name: String => "name";
        mutable value: CredentialSource => "value";
        mutable label: String => "label", "Option::is_none";
    }
}

type_docs! {
    AuthSchemeObject3Docs,
    "A named header, e.g. `x-api-key`.",
}

literals! {
    internal inline AuthSchemeObject4Kind {
        Dynamic => "dynamic",
    }
}

record! {
    #[doc = "Arbitrary headers resolved per operation."]
    internal inline host AuthSchemeObject4 {
        mutable kind: AuthSchemeObject4Kind => "kind";
        mutable resolve:
            JsFn<
                (
                    OptArg<symbols::Signal, AbortSignal>,
                    OptArg<symbols::Context, ModelInvocationContext>,
                    OptArg<symbols::Provider, String>,
                ),
                Either<Record<String, String>, Promise<Record<String, String>>>,
            > => "resolve";
    }
}

type_docs! {
    AuthSchemeObject4Docs,
    "Arbitrary headers resolved per operation.",
}

literals! {
    internal inline AuthSchemeObject5Kind {
        Query => "query",
    }
}

record! {
    #[doc = "A named query-string parameter, e.g. Azure's `?key=`. Never a header —"]
    #[doc = "the value reaches the URL instead — but still resolved alongside every"]
    #[doc = "other scheme and still redacted in logs by name."]
    internal inline host AuthSchemeObject5 {
        mutable kind: AuthSchemeObject5Kind => "kind";
        mutable name: String => "name";
        mutable value: CredentialSource => "value";
        mutable label: String => "label", "Option::is_none";
    }
}

type_docs! {
    AuthSchemeObject5Docs,
    "A named query-string parameter, e.g. Azure's `?key=`. Never a header —",
    "the value reaches the URL instead — but still resolved alongside every",
    "other scheme and still redacted in logs by name.",
}

union! {
    #[doc = "How requests are authenticated."]
    #[doc = ""]
    #[doc = "`dynamic` is the escape hatch that keeps OAuth out of subclass territory: it is"]
    #[doc = "called once per operation, so it can refresh a token, read a rotating secret, or"]
    #[doc = "add account-scoping headers."]
    exported named host AuthScheme as
        Either<
            Documented<AuthSchemeObjectDocs, AuthSchemeObject>,
            Either<
                Documented<AuthSchemeObject2Docs, AuthSchemeObject2>,
                Either<
                    Documented<AuthSchemeObject3Docs, AuthSchemeObject3>,
                    Either<
                        Documented<AuthSchemeObject4Docs, AuthSchemeObject4>,
                        Documented<AuthSchemeObject5Docs, AuthSchemeObject5>,
                    >,
                >,
            >,
        > {
        Object(AuthSchemeObject),
        Object2(AuthSchemeObject2),
        Object3(AuthSchemeObject3),
        Object4(AuthSchemeObject4),
        Object5(AuthSchemeObject5),
    }
}

record! {
    exported named data ResolvedAuth {
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly query: Readonly<Record<String, String>> => "query";
    }
}

record! {
    #[doc = "Normalize a single scheme or an array of schemes into an array."]
    #[doc = "\n"]
    #[doc = "Union several name/value records, case-insensitively, failing fast on a name two entries both set."]
    #[doc = "\n"]
    #[doc = "What `transformRequest` sees alongside the body."]
    exported named host RequestContext {
        #[doc = "Registered provider route."]
        readonly provider: String => "provider";
        #[doc = "Exact model id for this call."]
        readonly model: String => "model";
        #[doc = "Stable code-owned agent identity, when this call belongs to one and the caller supplied it."]
        readonly agent_id: String => "agentId", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    #[doc = "What a model-discovery hook receives."]
    exported named host ModelDiscoveryContext {
        #[doc = "The endpoint base, with no trailing slash."]
        readonly base_url: String => "baseUrl";
        #[doc = "Every header the request would carry, including authentication."]
        readonly headers: Readonly<Record<String, String>> => "headers";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Additive runtime context; legacy discovery hooks may ignore it."]
        readonly provider: String => "provider", "Option::is_none";
        #[doc = "Additive invocation context; legacy discovery hooks may ignore it."]
        readonly context: ModelInvocationContext => "context", "Option::is_none";
    }
}

record! {
    #[doc = "Configuration for {@link createHttpProvider}."]
    exported named host HttpProviderOptions<Dialect : Obj> {
        #[doc = "Human-readable name used in every diagnostic."]
        mutable display_name: String => "displayName";
        #[doc = "The wire protocol this endpoint speaks."]
        mutable protocol: WireProtocol<Dialect> => "protocol";
        #[doc = "Endpoint base; the protocol's path is appended."]
        mutable base_url: String => "baseUrl";
        #[doc = "Permit cleartext HTTP explicitly, for trusted local development only."]
        mutable allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "Captured fetch implementation for tests, custom runtimes, and transport policy."]
        mutable fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "How to authenticate. An array resolves every scheme and unions their"]
        #[doc = "headers — a gateway key alongside an upstream key, for instance. Each"]
        #[doc = "entry's headers are marked sensitive and redacted in logs; two entries"]
        #[doc = "producing the same header name fail fast, before either credential"]
        #[doc = "resolves."]
        mutable auth: Either<AuthScheme, ReadonlyArray<AuthScheme>> => "auth";
        #[doc = "Per-endpoint protocol knobs, merged over the protocol's defaults."]
        #[doc = ""]
        #[doc = "Partial, so a protocol can gain a knob without any endpoint needing an edit."]
        mutable dialect: Partial<Dialect> => "dialect", "Option::is_none";
        #[doc = "Extra static headers, or a resolver receiving `{ provider, agentId?, signal? }`."]
        mutable headers:
            Either<
                Record<String, String>,
                Paren<
                    JsFn<(Arg<symbols::Ctx, HeaderContext>,), Record<String, String>>,
                >,
            > => "headers", "Option::is_none";
        #[doc = "Override the request path every protocol would otherwise pick for itself"]
        #[doc = "(e.g. an Azure OpenAI deployment path). Applies uniformly to every request"]
        #[doc = "this endpoint sends; a protocol's own default stays in force when unset."]
        mutable path: String => "path", "Option::is_none";
        #[doc = "Extra query-string parameters, or a resolver for them (e.g. Azure's"]
        #[doc = "`api-version`). Never for secrets — a value here is NOT redacted in logs;"]
        #[doc = "put a credential in `auth` instead."]
        mutable query:
            Either<Record<String, String>, Paren<JsFn<(), Record<String, String>>>> => "query", "Option::is_none";
        #[doc = "Fields to deep-merge into the serialized body, route-wide. The caller's"]
        #[doc = "value always wins, even over a field the SDK set (`model`, `max_tokens`,"]
        #[doc = "`reasoning`, `stream`, …) — decision 12. A `null` value deletes the field."]
        mutable body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
        #[doc = "Last-resort hook with full authority over the body, run after `body` is"]
        #[doc = "merged in and right before the request is sent (and logged). Prefer"]
        #[doc = "`body` when a deep-merge already says what you mean."]
        mutable transform_request:
            JsFn<
                (
                    Arg<symbols::Body, Unknown>,
                    Arg<symbols::Ctx, RequestContext>,
                ),
                Unknown,
            > => "transformRequest", "Option::is_none";
        #[doc = "Advisory model catalog."]
        #[doc = ""]
        #[doc = "Requests are never restricted to it. Supply entries to declare capabilities"]
        #[doc = "the SDK cannot infer — most importantly image support, since an uncatalogued"]
        #[doc = "model is treated as text-only and its images are projected to text."]
        mutable models: ReadonlyArray<ProviderCatalogModel> => "models", "Option::is_none";
        #[doc = "Fetch the catalog from the endpoint instead of declaring it."]
        #[doc = ""]
        #[doc = "Result is memoized for {@link catalogTtlMs}. A failure here is NOT fatal:"]
        #[doc = "refusing the actual model call because a metadata request failed would be the"]
        #[doc = "wrong trade."]
        mutable discover_models:
            JsFn<
                (Arg<symbols::Context, ModelDiscoveryContext>,),
                Promise<ReadonlyArray<ProviderCatalogModel>>,
            > => "discoverModels", "Option::is_none";
        #[doc = "How long a discovered catalog is reused. Defaults to five minutes."]
        mutable catalog_ttl_ms: f64 => "catalogTtlMs", "Option::is_none";
        #[doc = "Additional opt-in lifetime for the last valid catalog after refresh failure."]
        mutable catalog_stale_ttl_ms: f64 => "catalogStaleTtlMs", "Option::is_none";
        #[doc = "Backoff after discovery failure before another refresh is attempted."]
        mutable catalog_failure_backoff_ms: f64 => "catalogFailureBackoffMs", "Option::is_none";
        #[doc = "Maximum catalog entries retained from static config or discovery. Defaults to 2,048."]
        mutable max_catalog_models: f64 => "maxCatalogModels", "Option::is_none";
        #[doc = "Maximum serialized catalog bytes retained. Defaults to 4 MiB."]
        mutable max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        #[doc = "Decorate resolved model metadata."]
        #[doc = ""]
        #[doc = "The hook for capabilities that come from the endpoint's configuration rather"]
        #[doc = "than its catalog — Anthropic uses it to advertise thinking budgets as"]
        #[doc = "selectable reasoning efforts."]
        mutable describe_model:
            JsFn<
                (
                    Arg<symbols::Info, ResolvedModelInfo>,
                    Arg<symbols::DialectValue, Dialect>,
                ),
                ResolvedModelInfo,
            > => "describeModel", "Option::is_none";
        #[doc = "Output cap when neither caller nor catalog names one."]
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Context capacity assumed for an uncatalogued model."]
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Idle bound while a stream read is outstanding."]
        mutable stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs", "Option::is_none";
        #[doc = "Opt-in end-to-end request/stream timeout; none by default (streamIdleTimeoutMs still cuts a silent \
            stream)."]
        mutable request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        #[doc = "Maximum serialized outbound request bytes. Defaults to 32 MiB."]
        mutable max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        #[doc = "Maximum cumulative successful response bytes. Defaults to 32 MiB."]
        mutable max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Maximum raw response chunks. Defaults to 100,000."]
        mutable max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        #[doc = "Maximum decoded SSE events accepted from one response."]
        mutable max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        #[doc = "Maximum characters accepted in one decoded SSE event."]
        mutable max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        #[doc = "Maximum non-success response bytes retained. Defaults to 1 MiB."]
        mutable max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        #[doc = "Maximum time granted to the optional request logger. Defaults to 5 seconds."]
        mutable request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "How this route's failures are classified as retryable. Classification"]
        #[doc = "only: nothing retries until the adapter is wrapped with `withRetry`."]
        mutable retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        #[doc = "Classify a status this endpoint reports specially."]
        #[doc = ""]
        #[doc = "Return `undefined` to fall through to the shared mapping, so an override only"]
        #[doc = "has to describe what is genuinely different."]
        mutable error_code:
            JsFn<
                (Arg<symbols::Status, f64>, Arg<symbols::Detail, String>),
                Either<String, Undefined>,
            > => "errorCode", "Option::is_none";
        #[doc = "Override the `accept` / `content-type` the pipeline sends."]
        mutable base_headers: Record<String, String> => "baseHeaders", "Option::is_none";
        #[doc = "Observe exact protocol-serialized requests immediately before `fetch`."]
        #[doc = "Credentials are redacted, but bodies still contain prompts and tool output."]
        #[doc = "@deprecated High-risk compatibility bridge. Prefer structured observation."]
        mutable request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        #[doc = "Observe the exact, header-redacted wire response once a stream ends."]
        #[doc = "`frames` is every decoded SSE event in this provider's own vocabulary,"]
        #[doc = "before `translate()` reshapes it — the counterpart `requestLogger` is"]
        #[doc = "missing entirely, and without it a trace can show what went out but not"]
        #[doc = "what came back."]
        mutable response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[ModelInvocationContext], [ResolvedModelInfo]] from "@alvin0/ai-agent-sdk-core";
        mixed [[type RetryPolicyConfig]] from "@alvin0/ai-agent-sdk-core";
        mixed [
            [type ProviderCatalogModel],
            [type ProviderRequestLogger],
            [type ProviderResponseLogger],
        ] from "../base/http-adapter.ts";
        mixed [[type WireProtocol]] from "../protocol/protocol.ts";
        type_only [[HeaderContext]] from "../common/endpoint-headers.ts";
    ]
    items [
        CredentialSource,
        AuthScheme,
        ResolvedAuth,
        RequestContext,
        ModelDiscoveryContext,
        HttpProviderOptions<Parameter<symbols::Dialect>>,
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
        Provider => "provider",
        Signal => "signal",
        Status => "status",
        TypeHeaderContext => "HeaderContext",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
