use super::super::super::*;
use super::super::mcp::client_api_types::McpAuthenticationKind;
use super::super::mcp::client_api_types::McpAuthorizationState;
use super::super::mcp::client_api_types::McpClientLifecycleOptions;
use super::super::mcp::client_api_types::McpClientState;
use super::super::mcp::client_api_types::McpClientStatus;
use super::super::mcp::client_api_types::McpProtocolState;
use super::super::mcp::client_api_types::McpTransportFactory;

external! { host Client => TypeClient }
external! { host Error => TypeError }
external! { data McpIntegrationFamily => TypeMcpIntegrationFamily }
external! { host SSEClientTransport => TypeSseClientTransport }
external! { host StreamableHTTPClientTransport => TypeStreamableHttpClientTransport }
external! { host ToolRegistry => TypeToolRegistry }

union! {
    exported named host OAuthCapableTransport {
        StreamableHttpClientTransport(StreamableHTTPClientTransport),
        SseClientTransport(SSEClientTransport),
    }
}

record! {
    exported named host PendingHttpAuthorization {
        readonly client: Client => "client";
        readonly transport: OAuthCapableTransport => "transport";
    }
}

record! {
    internal inline host McpConnectionHostPublishDetails {
        readonly authorization: McpAuthorizationState => "authorization", "Option::is_none";
        readonly protocol: McpProtocolState => "protocol", "Option::is_none";
    }
}

record! {
    exported named host McpConnectionHost {
        readonly server_name: String => "serverName";
        readonly options: McpClientLifecycleOptions => "options";
        readonly transport_factory: McpTransportFactory => "transportFactory";
        readonly fallback_transport_factory: Either<McpTransportFactory, Undefined> => "fallbackTransportFactory";
        readonly authentication_kind: McpAuthenticationKind => "authenticationKind";
        readonly integration_family: McpIntegrationFamily => "integrationFamily";
        readonly tool_call_timeout_ms: f64 => "toolCallTimeoutMs";
        readonly operation_timeout_ms: f64 => "operationTimeoutMs";
        readonly max_tools: f64 => "maxTools";
        readonly max_catalog_bytes: f64 => "maxCatalogBytes";
        readonly max_tool_result_bytes: f64 => "maxToolResultBytes";
        readonly registry: ToolRegistry => "registry";
        mutable tool_disposers: Vec<Paren<JsFn<(), Void>>> => "toolDisposers";
        mutable current: Either<Client, Undefined> => "current";
        mutable pending_authorization: Either<PendingHttpAuthorization, Undefined> => "pendingAuthorization";
        mutable sync_tail: Promise<Void> => "syncTail";
        mutable pending_tool_syncs: f64 => "pendingToolSyncs";
        readonly reconnect_attempts: f64 => "reconnectAttempts";
        mutable catalog_revision: f64 => "catalogRevision";
        readonly closed: bool => "closed";
        mutable current_state: McpClientState => "currentState";
        method accepts_generation: JsFn<(Arg<symbols::Generation, Client>,), bool> => "acceptsGeneration";
        method mark_connected: JsFn<(Arg<symbols::At, f64>,), Void> => "markConnected";
        method generation_down: JsFn<(Arg<symbols::Generation, Client>,), Void> => "generationDown";
        method schedule_reconnect: JsFn<(Arg<symbols::Error, Error>,), Void> => "scheduleReconnect";
        method close_generation: JsFn<(Arg<symbols::Generation, Client>,), Promise<bool>> => "closeGeneration";
        method publish:
            JsFn<
                (
                    Arg<symbols::Status, McpClientStatus>,
                    Arg<symbols::Attempt, f64>,
                    OptArg<symbols::Error, Error>,
                    OptArg<symbols::Details, McpConnectionHostPublishDetails>,
                ),
                Void,
            > => "publish";
    }
}

publish! {
    emit_0
    imports [
        type_only [[Client], [SSEClientTransport], [StreamableHTTPClientTransport]] from "@modelcontextprotocol/client";
        type_only [[ToolRegistry]] from "@alvin0/ai-agent-sdk-core/tools";
        type_only [
            [McpAuthenticationKind],
            [McpAuthorizationState],
            [McpClientLifecycleOptions],
            [McpClientState],
            [McpClientStatus],
            [McpProtocolState],
            [McpTransportFactory],
        ] from "./api-types.ts";
        type_only [[McpIntegrationFamily]] from "../common/integration-operation.ts";
    ]
    items [
        OAuthCapableTransport,
        PendingHttpAuthorization,
        McpConnectionHost,
    ]
}

pub mod symbols {
    symbols! {
        At => "at",
        Attempt => "attempt",
        Details => "details",
        Error => "error",
        Generation => "generation",
        Status => "status",
        TypeClient => "Client",
        TypeError => "Error",
        TypeMcpIntegrationFamily => "McpIntegrationFamily",
        TypeSseClientTransport => "SSEClientTransport",
        TypeStreamableHttpClientTransport => "StreamableHTTPClientTransport",
        TypeToolRegistry => "ToolRegistry",
    }
}
