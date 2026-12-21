use super::super::super::*;
use super::super::mcp::client_public_types::McpSseTransportOptions;
use super::super::mcp::client_public_types::McpStreamableHttpTransportOptions;
use super::super::mcp::client_public_types::McpTransport;
use super::super::mcp::client_public_types::McpVersionNegotiationMode;

external! { host Error => TypeError }
external! { object JsonObject => TypeJsonObject }
external! { host RequestInit => TypeRequestInit }
external! { host SdkLogger => TypeSdkLogger }
external! { data SupportSafeError => TypeSupportSafeError }
external! { host ToolCatalog => TypeToolCatalog }
external! { host ToolFilter => TypeToolFilter }
external! { host URL => TypeUrl }

record! {
    exported named data McpReconnectOptions {
        readonly enabled: bool => "enabled", "Option::is_none";
        readonly initial_delay_ms: f64 => "initialDelayMs", "Option::is_none";
        readonly max_delay_ms: f64 => "maxDelayMs", "Option::is_none";
        readonly max_attempts: f64 => "maxAttempts", "Option::is_none";
    }
}

record! {
    exported named data ResolvedMcpReconnectOptions {
        readonly enabled: bool => "enabled";
        readonly initial_delay_ms: f64 => "initialDelayMs";
        readonly max_delay_ms: f64 => "maxDelayMs";
        readonly max_attempts: f64 => "maxAttempts";
    }
}

literals! {
    exported named McpClientStatus {
        Idle => "idle",
        Connecting => "connecting",
        AuthorizationRequired => "authorization-required",
        AuthenticationRequired => "authentication-required",
        AuthenticationFailed => "authentication-failed",
        OauthAuthorizationRequired => "oauth-authorization-required",
        ScopeAuthorizationRequired => "scope-authorization-required",
        Ready => "ready",
        Reconnecting => "reconnecting",
        Failed => "failed",
        Closed => "closed",
    }
}

literals! {
    exported named McpAuthenticationKind {
        None => "none",
        Bearer => "bearer",
        Oauth => "oauth",
        Unknown => "unknown",
    }
}

literals! {
    exported named McpTransportKind {
        StreamableHttp => "streamable-http",
        Sse => "sse",
        Custom => "custom",
    }
}

literals! {
    internal inline McpAuthorizationStateReason {
        CredentialsRequired => "credentials-required",
        InvalidCredentials => "invalid-credentials",
        AuthorizationCodeRequired => "authorization-code-required",
        InsufficientScope => "insufficient-scope",
    }
}

record! {
    exported named data McpAuthorizationState {
        readonly kind: McpAuthenticationKind => "kind";
        readonly reason: McpAuthorizationStateReason => "reason";
        readonly required_scope: String => "requiredScope", "Option::is_none";
    }
}

literals! {
    internal inline McpProtocolStateEra {
        Modern => "modern",
        Legacy => "legacy",
    }
}

record! {
    exported named data McpProtocolState {
        readonly era: McpProtocolStateEra => "era";
        readonly version: String => "version", "Option::is_none";
        readonly transport: McpTransportKind => "transport";
        readonly fallback: bool => "fallback";
    }
}

record! {
    exported named host McpClientState {
        readonly status: McpClientStatus => "status";
        readonly server_name: String => "serverName";
        readonly attempt: f64 => "attempt";
        readonly error: Error => "error", "Option::is_none";
        readonly authorization: McpAuthorizationState => "authorization", "Option::is_none";
        readonly protocol: McpProtocolState => "protocol", "Option::is_none";
        readonly catalog_revision: f64 => "catalogRevision";
        readonly support_error: SupportSafeError => "supportError", "Option::is_none";
    }
}

record! {
    exported named host McpClientLifecycleOptions {
        readonly server_name: String => "serverName";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        readonly client_name: String => "clientName", "Option::is_none";
        readonly client_version: String => "clientVersion", "Option::is_none";
        readonly protocol: McpVersionNegotiationMode => "protocol", "Option::is_none";
        readonly reconnect: Either<McpReconnectOptions, Bool<false>> => "reconnect", "Option::is_none";
        readonly tool_filter: ToolFilter => "toolFilter", "Option::is_none";
        readonly prefix_tool_names: bool => "prefixToolNames", "Option::is_none";
        #[doc = "Opt-in per-tool-call deadline; none by default."]
        readonly tool_call_timeout_ms: f64 => "toolCallTimeoutMs", "Option::is_none";
        #[doc = "Opt-in deadline for connect, discovery, HTTP requests and other operations; none by default."]
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        readonly close_timeout_ms: f64 => "closeTimeoutMs", "Option::is_none";
        readonly max_tools: f64 => "maxTools", "Option::is_none";
        readonly max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        readonly max_tool_result_bytes: f64 => "maxToolResultBytes", "Option::is_none";
        readonly trust_read_only_annotations: bool => "trustReadOnlyAnnotations", "Option::is_none";
        readonly on_state_change:
            JsFn<(Arg<symbols::State, McpClientState>,), Void> => "onStateChange", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

literals! {
    internal inline McpHttpClientOptionsHeadersKey {
        Headers => "headers",
    }
}

literals! {
    internal inline McpHttpClientOptionsTransportPart1Argument2 {
        RequestInit => "requestInit",
    }
}

record! {
    internal inline host McpHttpClientOptionsTransportPart2 {
        readonly request_init: RequestInit => "requestInit", "Option::is_none";
    }
}

record! {
    internal inline host McpHttpClientOptionsLegacySseObject {
        readonly url: Either<String, URL> => "url", "Option::is_none";
        readonly transport: McpSseTransportOptions => "transport", "Option::is_none";
    }
}

union! {
    internal inline host McpHttpClientOptionsLegacySse {
        Variant(Bool<false>),
        Object(McpHttpClientOptionsLegacySseObject),
    }
}

record! {
    exported named host McpHttpClientOptions
        extends [McpClientLifecycleOptions]
        flatten [base: McpClientLifecycleOptions] {
        readonly url: Either<String, URL> => "url";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        readonly headers: Index<RequestInit, McpHttpClientOptionsHeadersKey> => "headers", "Option::is_none";
        readonly allowed_origins: ReadonlyArray<String> => "allowedOrigins", "Option::is_none";
        readonly require_https: bool => "requireHttps", "Option::is_none";
        readonly allow_private_network: bool => "allowPrivateNetwork", "Option::is_none";
        readonly allow_redirects: bool => "allowRedirects", "Option::is_none";
        #[doc = "Final host policy hook, awaited immediately before every request and"]
        #[doc = "redirect under the operation's absolute deadline. The signal is cancelled"]
        #[doc = "on caller abort or timeout. A server can resolve DNS here; pair it with a"]
        #[doc = "fetch/egress layer that pins the validated address to eliminate"]
        #[doc = "validation/connect races."]
        readonly validate_endpoint:
            JsFn<
                (Arg<symbols::Url, URL>, Arg<symbols::Signal, AbortSignal>),
                Either<Void, Promise<Void>>,
            > => "validateEndpoint", "Option::is_none";
        readonly max_transport_bytes: f64 => "maxTransportBytes", "Option::is_none";
        readonly transport:
            And<
                Omit<
                    McpStreamableHttpTransportOptions,
                    McpHttpClientOptionsTransportPart1Argument2,
                >,
                McpHttpClientOptionsTransportPart2,
            > => "transport", "Option::is_none";
        readonly legacy_sse: McpHttpClientOptionsLegacySse => "legacySse", "Option::is_none";
    }
}

record! {
    internal inline data McpToolResultValueShapePart2 {
        readonly content: ReadonlyArray<JsonValue> => "content";
        readonly structured_content: JsonValue => "structuredContent", "Option::is_none";
    }
}

alias! {
    exported McpToolResultValue = And<McpToolResultValueShapePart2, JsonObject>
        as And<JsonObject, McpToolResultValueShapePart2>;
}

alias! {
    exported McpTransportFactory = JsFn<(), McpTransport>;
}

literals! {
    internal inline McpClientRuntimeOptionsIntegrationFamily {
        McpHttpClient => "mcp-http-client",
        McpStdioClient => "mcp-stdio-client",
    }
}

record! {
    exported named host McpClientRuntimeOptions {
        readonly authentication_kind: McpAuthenticationKind => "authenticationKind", "Option::is_none";
        readonly fallback_transport_factory: McpTransportFactory => "fallbackTransportFactory", "Option::is_none";
        #[doc = "Internal transport family supplied by the official HTTP/stdio factories."]
        readonly integration_family: McpClientRuntimeOptionsIntegrationFamily => "integrationFamily", "Option::is_none";
    }
}

record! {
    exported named host McpOAuthCallbackOptions {
        readonly expected_state: String => "expectedState";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

literals! {
    internal inline McpCloseReportState {
        Closed => "closed",
    }
}

record! {
    exported named data McpCloseReport {
        readonly state: McpCloseReportState => "state";
        readonly deadline_reached: bool => "deadlineReached";
        readonly unsettled_operations: f64 => "unsettledOperations";
        readonly error: SupportSafeError => "error", "Option::is_none";
    }
}

record! {
    exported named host McpConnectionPublicShape {
        readonly server_name: String => "serverName";
        readonly tools: ToolCatalog => "tools";
    }
}

publish! {
    emit_0
    imports [
        type_only [[ToolCatalog], [ToolFilter]] from "@alvin0/ai-agent-sdk-core/tools";
        type_only [[JsonObject], [JsonValue]] from "@alvin0/ai-agent-sdk-core";
        type_only [[SdkLogger]] from "@alvin0/ai-agent-sdk-core";
        type_only [[SupportSafeError]] from "@alvin0/ai-agent-sdk-core";
        type_only [
            [McpSseTransportOptions],
            [McpStreamableHttpTransportOptions],
            [McpTransport],
            [McpVersionNegotiationMode],
        ] from "./public-types.ts";
    ]
    items [
        McpReconnectOptions,
        ResolvedMcpReconnectOptions,
        McpClientStatus,
        McpAuthenticationKind,
        McpTransportKind,
        McpAuthorizationState,
        McpProtocolState,
        McpClientState,
        McpClientLifecycleOptions,
        McpHttpClientOptions,
        McpToolResultValue,
        McpTransportFactory,
        McpClientRuntimeOptions,
        McpOAuthCallbackOptions,
        McpCloseReport,
        McpConnectionPublicShape,
    ]
}

pub mod symbols {
    symbols! {
        Signal => "signal",
        State => "state",
        TypeError => "Error",
        TypeJsonObject => "JsonObject",
        TypeRequestInit => "RequestInit",
        TypeSdkLogger => "SdkLogger",
        TypeSupportSafeError => "SupportSafeError",
        TypeToolCatalog => "ToolCatalog",
        TypeToolFilter => "ToolFilter",
        TypeUrl => "URL",
        Url => "url",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
