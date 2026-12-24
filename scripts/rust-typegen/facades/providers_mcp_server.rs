//! mcp-server facades: integration operations, preferred state, cached input schemas, export
//! registration and the advanced server and handler, forwarding to `serverGlue('surface')`.

use super::super::{
    Binding::{Type, Value},
    Docs, Module, link,
};
use super::a2a::{Params, Surface, hooks, surfaces};
use super::codex_surface::{comment, verbatim};

fn glue(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action).bridge("", "serverGlue")
}

pub(super) fn integration_operation(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(module, false, &[Value("serverGlue")], "./rust.ts");
    verbatim(module, "export const MCP_SERVER_INTEGRATION_OPERATIONS = Object.freeze({
  'mcp-web-server': Object.freeze(['request', 'tool-call', 'agent-call']),
  'mcp-stdio-server': Object.freeze(['request', 'tool-call', 'agent-call', 'close']),
} as const)

export type McpServerIntegrationFamily = keyof typeof MCP_SERVER_INTEGRATION_OPERATIONS
export type McpServerIntegrationOperation =
  (typeof MCP_SERVER_INTEGRATION_OPERATIONS)[McpServerIntegrationFamily][number]

export interface IntegrationAttempt { success(): void; fail(errorCode?: string): void; abort(): void }
export interface IntegrationOperation extends IntegrationAttempt { attempt(attemptNumber: number): IntegrationAttempt }");
    hooks(module, &["ModelAdapter"]);
    let begin = &[
        ("logger", "SdkLogger | undefined"),
        ("family", "McpServerIntegrationFamily"),
        ("operation", "McpServerIntegrationOperation"),
    ];
    surfaces(
        module,
        vec![
            glue("beginIntegrationOperation", begin, "IntegrationOperation", "begin"),
            glue("integrationErrorCode", &[("error", "unknown")], "string", "errorCode"),
            glue(
                "integrationChildLogger",
                &[("logger", "SdkLogger | undefined"), ("scope", "string")],
                "SdkLogger | undefined",
                "child",
            ),
        ],
    );
}

pub(super) fn preferred_state(module: &mut Module) {
    link(
        module,
        false,
        &[Type("RuntimeAgentResponse")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(
        module,
        false,
        &[Type("SdkMcpRequestContext"), Type("SdkMcpServer")],
        "./server-public-types.ts",
    );
    link(module, false, &[Value("serverGlue")], "./rust.ts");
    verbatim(
        module,
        "export type McpServerRuntimeFamily = 'mcp-web-server' | 'mcp-stdio-server'

export interface PreferredServerState {
  readonly agents: Readonly<Record<string, PreferredServerAgent>>
}

export interface PreferredServerAgent {
  generate(input: string, options: { readonly signal?: AbortSignal }): Promise<RuntimeAgentResponse>
}

export type InternalMcpServerFactory = (
  request: SdkMcpRequestContext,
  family: McpServerRuntimeFamily,
) => SdkMcpServer

export const MCP_WEB_SERVER_FACTORY = Symbol.for('ai-agent-sdk.mcp-web-server.factory.v1')

const STATES = new WeakMap<object, PreferredServerState>()",
    );
    hooks(module, &["STATES", "MCP_WEB_SERVER_FACTORY"]);
    let pair = &[("source", "object"), ("target", "object")];
    surfaces(
        module,
        vec![
            glue(
                "attachPreferredState",
                &[("options", "object"), ("state", "PreferredServerState")],
                "void",
                "attachState",
            ),
            glue("copyPreferredState", pair, "void", "copyState"),
            glue(
                "preferredState",
                &[("options", "object")],
                "PreferredServerState | undefined",
                "state",
            ),
            glue(
                "internalMcpServerFactory",
                &[("value", "unknown")],
                "InternalMcpServerFactory | undefined",
                "serverFactory",
            ),
        ],
    );
}

pub(super) fn input_schema(module: &mut Module) {
    link(
        module,
        false,
        &[Value("fromJsonSchema")],
        "@modelcontextprotocol/server",
    );
    link(
        module,
        false,
        &[Value("DefaultJsonSchemaValidator")],
        "@modelcontextprotocol/server/_shims",
    );
    link(module, false, &[Value("serverGlue")], "../common/rust.ts");
    verbatim(
        module,
        "type InputSchema = Parameters<typeof fromJsonSchema>[0]
type CapturedSchema = ReturnType<typeof fromJsonSchema>

// The upstream default is a module-wide AJV cache. A fresh clone on every
// HTTP request otherwise leaves every compiled schema in that cache forever.
// This exported shim selects the upstream Node, browser or Worker validator.
const SCHEMAS = new WeakMap<object, { readonly serialized: string; readonly value: CapturedSchema }>()",
    );
    hooks(module, &["SCHEMAS", "fromJsonSchema", "DefaultJsonSchemaValidator"]);
    let docs: Docs = &["Reuse a schema's validator while its source lives, refreshing after caller edits."];
    let params = &[("schema", "InputSchema"), ("owner?", "object")];
    glue(
        "captureInputSchema",
        params,
        "ReturnType<typeof fromJsonSchema<T>>",
        "inputSchema",
    )
    .docs(docs)
    .generic()
    .emit(module);
}

pub(super) fn advanced_registration(module: &mut Module) {
    link(module, false, &[Type("McpServer")], "@modelcontextprotocol/server");
    link(
        module,
        false,
        &[Value("preferredState")],
        "../common/preferred-state.ts",
    );
    link(module, false, &[Value("serverGlue")], "../common/rust.ts");
    link(
        module,
        false,
        &[Type("SdkMcpRequestContext")],
        "../common/server-public-types.ts",
    );
    link(module, false, &[Type("SdkMcpServerOptions")], "./advanced-types.ts");
    link(
        module,
        false,
        &[
            Value("assertIdentity"),
            Value("serializedBytes"),
            Type("ResolvedMcpServerLimits"),
        ],
        "./advanced-support.ts",
    );
    link(
        module,
        false,
        &[Value("callAgent"), Value("callRuntimeAgent"), Value("callSdkTool")],
        "./advanced-calls.ts",
    );
    link(module, false, &[Value("captureInputSchema")], "./input-schema.ts");
    verbatim(
        module,
        "const agentInputSchema = {
  type: 'object' as const,
  properties: {
    input: { type: 'string' as const, minLength: 1 },
    conversationId: { type: 'string' as const, minLength: 1 },
  },
  required: ['input'], additionalProperties: false,
}
const runtimeAgentInputSchema = {
  type: 'object' as const, properties: { input: { type: 'string' as const, minLength: 1 } },
  required: ['input'], additionalProperties: false,
}

interface RegistrationContext {
  server: McpServer; names: Set<string>; options: SdkMcpServerOptions; request: SdkMcpRequestContext;
}",
    );
    let names = [
        "preferredState",
        "assertIdentity",
        "serializedBytes",
        "callSdkTool",
        "callAgent",
        "callRuntimeAgent",
        "captureInputSchema",
        "agentInputSchema",
        "runtimeAgentInputSchema",
    ];
    hooks(module, &names);
    let params = &[("ctx", "RegistrationContext"), ("limits", "ResolvedMcpServerLimits")];
    glue("registerExports", params, "void", "register").emit(module);
}

pub(super) fn advanced(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireMcpServerBridge"), Value("serverGlue")],
        "../common/rust.ts",
    );
    comment(
        module,
        &["Export SDK tools and agents as a Universal fetch-shaped MCP server."],
        0,
    );
    link(
        module,
        false,
        &[Value("McpServer"), Value("createMcpHandler")],
        "@modelcontextprotocol/server",
    );
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("copyPreferredState")],
        "../common/preferred-state.ts",
    );
    let types = [
        Type("SdkMcpHandlerOptions"),
        Type("SdkMcpHttpHandler"),
        Type("SdkMcpRequestContext"),
        Type("SdkMcpServer"),
    ];
    link(module, false, &types, "../common/server-public-types.ts");
    crate::companions::mcp_server::server_advanced::emit_0(module);
    crate::companions::mcp_server::server_advanced::emit_1(module);
    link(module, false, &[Type("SdkMcpServerOptions")], "./advanced-types.ts");
    link(
        module,
        false,
        &[Value("assertIdentity"), Value("resolveLimits")],
        "./advanced-support.ts",
    );
    link(module, false, &[Value("registerExports")], "./advanced-registration.ts");
    link(module, false, &[Value("serverFamily")], "./advanced-calls.ts");
    let names = [
        "ModelAdapter",
        "requireMcpServerBridge",
        "resolveLimits",
        "assertIdentity",
        "McpServer",
        "createMcpHandler",
        "serverFamily",
        "copyPreferredState",
        "registerExports",
    ];
    hooks(module, &names);
    let server: Docs = &["Create one MCP server instance for a connection or HTTP request."];
    let handler: Docs = &["Create a fetch-shaped API for hosts that accept Request/Response."];
    let options = ("options", "SdkMcpServerOptions");
    surfaces(
        module,
        vec![
            glue(
                "createSdkMcpServer",
                &[options, ("request?", "SdkMcpRequestContext")],
                "SdkMcpServer",
                "createServer",
            )
            .docs(server),
            glue(
                "createSdkMcpHandler",
                &[options, ("handlerOptions?", "SdkMcpHandlerOptions")],
                "SdkMcpHttpHandler",
                "createHandler",
            )
            .docs(handler),
        ],
    );
}

pub(super) fn config(module: &mut Module) {
    module.line(
        "export const MCP_TOOL_CALL = Object.freeze({ prefix: 'mcp:', turn: 1, step: 1, maxDelay: 0xffff_ffff })",
    );
    comment(
        module,
        &["Internal limits shared by preferred and advanced Universal MCP servers."],
        0,
    );
    verbatim(
        module,
        "export const MCP_SERVER_DEFAULTS = Object.freeze({
  maxExports: 1_024,
  maxDefinitionBytes: 4 * 1024 * 1024,
  maxInputBytes: 1024 * 1024,
  maxOutputBytes: 4 * 1024 * 1024,
  // Largest delay a timer honors: no practical deadline unless the host opts in to one.
  operationTimeoutMs: 2_147_483_647,
  teardownTimeoutMs: 30_000,
  observerTimeoutMs: 5_000,
})",
    );
}
