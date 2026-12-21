use super::super::super::*;
use super::super::mcp_server::common_server_public_types::SdkMcpCallContext;
use super::super::mcp_server::common_server_public_types::SdkMcpRequestContext;

external! { host AgentSession => TypeAgentSession }
external! { host ApprovalBroker => TypeApprovalBroker }
external! { host DefinedAgent => TypeDefinedAgent }
external! { host SdkLogger => TypeSdkLogger }
external! { host ToolCatalog => TypeToolCatalog }
external! { host ToolInterceptor => TypeToolInterceptor }

record! {
    exported named host McpAgentSessionContext {
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly request: SdkMcpRequestContext => "request";
        readonly call: SdkMcpCallContext => "call";
    }
}

record! {
    exported named host McpAgentTool {
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
        readonly agent: DefinedAgent => "agent";
        #[doc = "Host-owned persistence seam: return a fresh or resumed session."]
        readonly create_session:
            JsFn<
                (Arg<symbols::Context, McpAgentSessionContext>,),
                Either<AgentSession, Promise<AgentSession>>,
            > => "createSession";
    }
}

literals! {
    internal inline McpServerErrorContextOperation {
        Tool => "tool",
        Agent => "agent",
    }
}

record! {
    exported named data McpServerErrorContext {
        readonly operation: McpServerErrorContextOperation => "operation";
        readonly export_name: String => "exportName";
        readonly request_id: String => "requestId";
    }
}

literals! {
    internal inline SdkMcpServerOptionsIntegrationFamily {
        McpWebServer => "mcp-web-server",
        McpStdioServer => "mcp-stdio-server",
    }
}

record! {
    exported named host SdkMcpServerOptions {
        readonly name: String => "name";
        readonly version: String => "version";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        #[doc = "Internal family selected by the official Web/stdio host factory."]
        readonly integration_family: SdkMcpServerOptionsIntegrationFamily => "integrationFamily", "Option::is_none";
        readonly instructions: String => "instructions", "Option::is_none";
        #[doc = "SDK tools exposed through the existing validation/policy pipeline."]
        readonly tools: ToolCatalog => "tools", "Option::is_none";
        readonly agents: ReadonlyArray<McpAgentTool> => "agents", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        #[doc = "Maximum exported tools and agents. Defaults to 1,024."]
        readonly max_exports: f64 => "maxExports", "Option::is_none";
        #[doc = "Maximum serialized export schema bytes. Defaults to 4 MiB."]
        readonly max_definition_bytes: f64 => "maxDefinitionBytes", "Option::is_none";
        #[doc = "Maximum serialized request arguments. Defaults to 1 MiB."]
        readonly max_input_bytes: f64 => "maxInputBytes", "Option::is_none";
        #[doc = "Maximum serialized tool/agent result. Defaults to 4 MiB."]
        readonly max_output_bytes: f64 => "maxOutputBytes", "Option::is_none";
        #[doc = "Default tool/agent operation deadline. Defaults to 10 minutes."]
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait after cancellation. Defaults to 30 seconds."]
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        #[doc = "Maximum time granted to the diagnostic observer. Defaults to 5 seconds."]
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
        #[doc = "Report host/runtime failures without giving the observer control over request completion."]
        readonly on_error:
            JsFn<
                (
                    Arg<symbols::Error, Unknown>,
                    Arg<symbols::Context, McpServerErrorContext>,
                ),
                Either<Void, Promise<Void>>,
            > => "onError", "Option::is_none";
        #[doc = "Opt in to returning internal exception messages to remote callers. Defaults to false."]
        readonly expose_internal_errors: bool => "exposeInternalErrors", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[AgentSession], [DefinedAgent]] from "@alvin0/ai-agent-sdk-core/agent";
        type_only [
            [ApprovalBroker],
            [SdkLogger],
            [ToolCatalog],
            [ToolInterceptor],
        ] from "@alvin0/ai-agent-sdk-core/tools";
        type_only [[SdkMcpCallContext], [SdkMcpRequestContext]] from "../common/server-public-types.ts";
    ]
    items [
        McpAgentSessionContext,
        McpAgentTool,
        McpServerErrorContext,
        SdkMcpServerOptions,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Error => "error",
        TypeAgentSession => "AgentSession",
        TypeApprovalBroker => "ApprovalBroker",
        TypeDefinedAgent => "DefinedAgent",
        TypeSdkLogger => "SdkLogger",
        TypeToolCatalog => "ToolCatalog",
        TypeToolInterceptor => "ToolInterceptor",
    }
}
