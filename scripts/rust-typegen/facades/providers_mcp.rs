//! mcp client facades: support errors, value checks, runtime helpers, integration operations,
//! effect tasks, close plans, tool results, remote tool bridges, authorization and catalog sync,
//! all forwarding to the `mcpJsBridge('surface')` glue.

use super::super::{
    Binding::{Type, Value},
    Docs, Module, link,
};
use super::a2a::{Params, Surface, hooks, surfaces};
use super::codex_surface::{comment, verbatim};

#[path = "../../../rust/core/src/mcp/defaults.rs"]
mod defaults;

const INDEX: &str = "../internal/rust-runtime/index.ts";
const CORE: &str = "@alvin0/ai-agent-sdk-core";
const TOOLS: &str = "@alvin0/ai-agent-sdk-core/tools";
const PROTOCOL: &str = "@modelcontextprotocol/client";

fn mcp(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action).bridge("requireMcpRuntime", "mcpJsBridge")
}

fn runtime(module: &mut Module, path: &str) {
    link(module, false, &[Value("requireMcpRuntime")], path);
}

pub(super) fn support_error(module: &mut Module) {
    link(module, false, &[Type("SupportSafeError")], CORE);
    runtime(module, INDEX);
    verbatim(
        module,
        "const NO_USAGE = Object.freeze({ logicalCalls: 0, attempts: 0, complete: 0, partial: 0,
  estimated: 0, missing: 0, notApplicable: 0, possiblyBilledAttemptsWithoutUsage: 0 })",
    );
    hooks(module, &["NO_USAGE"]);
    let params = &[("code", "string"), ("stage", "string"), ("message", "string")];
    mcp("mcpSupportError", params, "SupportSafeError", "supportError").emit(module);
}

pub(super) fn value_host(module: &mut Module) {
    link(module, false, &[Value("isJsonValue"), Type("JsonValue")], CORE);
    link(module, false, &[Type("ToolFilter")], TOOLS);
    link(module, false, &[Type("McpClientLifecycleOptions")], "./api-types.ts");
    runtime(module, INDEX);
    hooks(module, &["isJsonValue"]);
    let filter = ("toolFilter", "ToolFilter | undefined");
    surfaces(
        module,
        vec![
            mcp(
                "isJsonObject",
                &[("value", "unknown")],
                "value is Record<string, JsonValue>",
                "isJsonObject",
            )
            .cast("boolean"),
            mcp("serializedBytes", &[("value", "unknown")], "number", "serializedBytes"),
            mcp("errorOf", &[("value", "unknown")], "Error", "errorOf"),
            mcp("snapshotToolFilter", &[filter], "ToolFilter | undefined", "toolFilter"),
            mcp(
                "snapshotLifecycleOptions",
                &[("options", "McpClientLifecycleOptions"), filter],
                "McpClientLifecycleOptions",
                "lifecycleOptions",
            ),
        ],
    );
}

pub(super) fn runtime_helpers(module: &mut Module) {
    link(
        module,
        false,
        &[Type("McpReconnectOptions"), Type("ResolvedMcpReconnectOptions")],
        "./api-types.ts",
    );
    runtime(module, INDEX);
    module.line("export * from './operation-host.ts'");
    module.line("export * from './value-host.ts'");
    hooks(module, &[]);
    let input = &[("input", "McpReconnectOptions | false | undefined")];
    let number = &[("value", "number"), ("field", "string")];
    surfaces(
        module,
        vec![
            mcp(
                "resolveMcpReconnectOptions",
                input,
                "ResolvedMcpReconnectOptions",
                "reconnectOptions",
            ),
            mcp(
                "publicToolName",
                &[
                    ("serverName", "string"),
                    ("remoteName", "string"),
                    ("prefixed", "boolean"),
                ],
                "string",
                "toolName",
            ),
            mcp("assertServerName", &[("name", "string")], "void", "serverName"),
            mcp("positiveSafeInteger", number, "number", "positiveInteger"),
            mcp("timeoutMilliseconds", number, "number", "timeout"),
        ],
    );
}

pub(super) fn integration_operation(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], CORE);
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    runtime(module, INDEX);
    verbatim(module, "export const MCP_INTEGRATION_OPERATIONS = Object.freeze({
  'mcp-http-client': Object.freeze(['connect', 'authenticate', 'catalog-refresh', 'reconnect', 'tool-call', 'close']),
  'mcp-stdio-client': Object.freeze(['connect', 'catalog-refresh', 'reconnect', 'tool-call', 'close']),
  'mcp-web-server': Object.freeze(['request', 'tool-call', 'agent-call']),
  'mcp-stdio-server': Object.freeze(['request', 'tool-call', 'agent-call', 'close']),
} as const)

export type McpIntegrationFamily = keyof typeof MCP_INTEGRATION_OPERATIONS
export type McpIntegrationOperationName = (typeof MCP_INTEGRATION_OPERATIONS)[McpIntegrationFamily][number]

export interface IntegrationAttempt { success(): void; fail(errorCode?: string): void; abort(): void }
export interface IntegrationOperation extends IntegrationAttempt { attempt(attemptNumber: number): IntegrationAttempt }");
    hooks(module, &["ModelAdapter"]);
    let begin = &[
        ("logger", "SdkLogger | undefined"),
        ("family", "McpIntegrationFamily"),
        ("operation", "McpIntegrationOperationName"),
    ];
    surfaces(
        module,
        vec![
            mcp("beginIntegrationOperation", begin, "IntegrationOperation", "begin"),
            mcp("integrationErrorCode", &[("error", "unknown")], "string", "errorCode"),
            mcp(
                "integrationChildLogger",
                &[("logger", "SdkLogger | undefined"), ("scope", "string")],
                "SdkLogger | undefined",
                "child",
            ),
        ],
    );
}

pub(super) fn effects(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], CORE);
    runtime(module, "./rust-runtime/index.ts");
    module.line("export type McpCallback = (payload: unknown, signal: AbortSignal) => unknown | Promise<unknown>");
    hooks(module, &["ModelAdapter", "requireMcpRuntime"]);
    let params = &[
        ("operation", "string"),
        ("input", "unknown"),
        ("callbacks", "ReadonlyMap<string, McpCallback>"),
        ("signal?", "AbortSignal"),
        ("settleAfterAbort?", "boolean"),
    ];
    mcp("runMcpTask", params, "Promise<T>", "runTask")
        .generic()
        .emit(module);
}

pub(super) fn close(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], CORE);
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(module, false, &[Type("McpCloseReport")], "./api-types.ts");
    link(
        module,
        false,
        &[Type("McpIntegrationFamily")],
        "../common/integration-operation.ts",
    );
    link(module, false, &[Value("mcpSupportError")], "../common/support-error.ts");
    runtime(module, INDEX);
    verbatim(
        module,
        "export interface McpClosePlan {
  readonly logger?: SdkLogger
  readonly family: McpIntegrationFamily
  readonly timeoutMs: number
  readonly tasks: readonly (() => Promise<unknown>)[]
  readonly signal?: AbortSignal
}",
    );
    hooks(module, &["ModelAdapter", "requireMcpRuntime", "mcpSupportError"]);
    let docs: Docs = &["Run every cleanup task under one deadline and retain only support-safe outcomes."];
    mcp(
        "executeMcpClosePlan",
        &[("plan", "McpClosePlan")],
        "Promise<McpCloseReport>",
        "close",
    )
    .docs(docs)
    .emit(module);
}

pub(super) fn connection_policy(module: &mut Module) {
    link(module, false, &[Value("requireMcpRuntime"), Type("McpPolicy")], INDEX);
    link(module, false, &[Type("ResolvedMcpReconnectOptions")], "./api-types.ts");
    for (name, value) in [
        ("RECONNECT_IGNORED", -1),
        ("RECONNECT_DISABLED", -2),
        ("RECONNECT_EXHAUSTED", -3),
    ] {
        module.line(&format!("export const {name} = {value}"));
    }
    hooks(module, &["requireMcpRuntime"]);
    mcp(
        "createMcpPolicy",
        &[("options", "ResolvedMcpReconnectOptions")],
        "McpPolicy",
        "policy",
    )
    .emit(module);
}

const DEADLINE_DOCS: Docs = &[
    "Largest delay a timer honors. Used as the default tool-call and operation deadline, which means no",
    "practical deadline: the MCP SDK otherwise imposes its own 60-second request default.",
];

pub(super) fn config(module: &mut Module) {
    comment(module, DEADLINE_DOCS, 0);
    module.line("export const MCP_NO_DEADLINE_MS = 2_147_483_647");
    module.line("");
    comment(
        module,
        &["Internal defaults shared by MCP client lifecycle, HTTP policy, and reconnect code."],
        0,
    );
    module.line("export const MCP_CLIENT_DEFAULTS = Object.freeze({");
    module.line("  // Opt-in: a long remote tool call (or its HTTP/SSE response) is never cut by default.");
    let count = format!("{}_{:03}", defaults::MAX_TOOLS / 1000, defaults::MAX_TOOLS % 1000);
    let mib = |size: u32| format!("{} * 1024 * 1024", size / (1024 * 1024));
    let fields = [
        ("toolCallTimeoutMs", "MCP_NO_DEADLINE_MS"),
        ("operationTimeoutMs", "MCP_NO_DEADLINE_MS"),
        ("closeTimeoutMs", "30_000"),
        ("maxTools", count.as_str()),
        ("maxCatalogBytes", &mib(defaults::CATALOG)),
        ("maxToolResultBytes", &mib(defaults::RESULT)),
        ("maxTransportBytes", &mib(defaults::TRANSPORT)),
        ("maxRedirectHops", "10"),
    ];
    for (key, value) in fields {
        module.line(&format!("  {key}: {value},"));
    }
    module.line("})");
}

pub(super) fn result(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("ContentBlock"),
            Type("JsonValue"),
            Type("SupportSafeError"),
            Value("isJsonValue"),
        ],
        CORE,
    );
    let types = [
        Type("McpClientStatus"),
        Type("McpCloseReport"),
        Type("McpProtocolState"),
        Type("McpToolResultValue"),
        Type("McpTransportKind"),
    ];
    link(module, false, &types, "./api-types.ts");
    link(module, false, &[Type("McpCallToolResult")], "./public-types.ts");
    link(
        module,
        false,
        &[Value("mcpDispatch"), Value("requireMcpRuntime")],
        INDEX,
    );
    verbatim(
        module,
        r##"export class McpRemoteToolError extends Error {
  readonly result: McpCallToolResult
  constructor(serverName: string, toolName: string, result: McpCallToolResult) {
    super(mcpDispatch<string>('remoteToolError', { serverName, toolName, result }))
    this.name = 'McpRemoteToolError'
    this.result = result
  }
}

export type McpConnectionStage = 'transport' | 'authentication' | 'handshake' | 'catalog' | 'unknown'

export class McpConnectionError extends Error {
  readonly code = 'MCP_CONNECT_FAILED' as const
  constructor(
    readonly stage: McpConnectionStage,
    readonly failure: SupportSafeError,
    readonly cleanup: McpCloseReport,
    cause: unknown,
  ) {
    super(`MCP connection failed during ${stage}`, { cause })
    this.name = 'McpConnectionError'
  }
}"##,
    );
    hooks(module, &["isJsonValue"]);
    let client =
        "{ getNegotiatedProtocolVersion(): string | undefined; getProtocolEra(): 'modern' | 'legacy' | undefined }";
    let protocol = &[
        ("client", client),
        ("transport", "McpTransportKind"),
        ("fallback", "boolean"),
    ];
    surfaces(
        module,
        vec![
            mcp(
                "connectionFailureStage",
                &[("status", "McpClientStatus")],
                "McpConnectionStage",
                "failureStage",
            ),
            mcp("protocolState", protocol, "McpProtocolState", "protocolState"),
            mcp(
                "readResult",
                &[("result", "McpCallToolResult")],
                "McpToolResultValue",
                "readResult",
            ),
            mcp(
                "renderMcpResult",
                &[("value", "JsonValue | undefined")],
                "readonly ContentBlock[]",
                "renderResult",
            ),
        ],
    );
}

/// Hooks every remote tool needs: its definition, its call and its authorization outcome.
const TOOL_HOOKS: [&str; 7] = [
    "ModelAdapter",
    "requireMcpRuntime",
    "isJsonValue",
    "ToolError",
    "EXPERIMENTAL_NESTED_TOOL_ERROR_CODES",
    "McpRemoteToolError",
    "raceAbort",
];
const AUTHORIZATION_HOOKS: [&str; 4] = [
    "UnauthorizedError",
    "InsufficientScopeError",
    "StreamableHTTPClientTransport",
    "SSEClientTransport",
];

fn link_tool_hooks(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Value("isJsonValue"), Type("JsonValue")],
        CORE,
    );
    let tools = [
        Value("EXPERIMENTAL_NESTED_TOOL_ERROR_CODES"),
        Value("ToolError"),
        Type("ToolDefinition"),
    ];
    link(module, false, &tools, TOOLS);
    link(module, false, &[Value("McpRemoteToolError")], "./result.ts");
    link(module, false, &[Value("raceAbort")], "./runtime-helpers.ts");
    runtime(module, INDEX);
}

fn link_authorization_hooks(module: &mut Module, transport: bool) {
    let mut protocol = vec![
        Type("Client"),
        Value("InsufficientScopeError"),
        Value("SSEClientTransport"),
        Value("StreamableHTTPClientTransport"),
        Value("UnauthorizedError"),
    ];
    if transport {
        protocol.push(Type("Transport"));
    }
    link(module, false, &protocol, PROTOCOL);
    link(module, false, &[Type("McpConnectionHost")], "./connection-host.ts");
}

pub(super) fn tool_bridge(module: &mut Module) {
    link(module, false, &[Type("Client"), Type("Tool")], PROTOCOL);
    link_tool_hooks(module);
    link(
        module,
        false,
        &[Type("McpIntegrationFamily")],
        "../common/integration-operation.ts",
    );
    verbatim(
        module,
        "interface RemoteToolOwner {
  readonly serverName: string
  readonly toolCallTimeoutMs: number
  readonly maxToolResultBytes: number
  readonly integrationFamily: McpIntegrationFamily
  readonly trustReadOnlyAnnotations: boolean | undefined
  generation(): Client | undefined
  authorizationFailure(generation: Client, error: unknown): Promise<void>
}",
    );
    hooks(module, &TOOL_HOOKS);
    let params = &[
        ("owner", "RemoteToolOwner"),
        ("publicName", "string"),
        ("remote", "Tool"),
    ];
    mcp(
        "bridgeRemoteTool",
        params,
        "ToolDefinition<Record<string, JsonValue>>",
        "bridgeRemoteTool",
    )
    .emit(module);
}

pub(super) fn connection_authorization(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], CORE);
    link_authorization_hooks(module, true);
    link(
        module,
        false,
        &[Type("IntegrationOperation")],
        "../common/integration-operation.ts",
    );
    runtime(module, INDEX);
    let names: Vec<&str> = ["ModelAdapter"].into_iter().chain(AUTHORIZATION_HOOKS).collect();
    hooks(module, &names);
    let host = ("host", "McpConnectionHost");
    let generation = ("generation", "Client");
    let context = "{ error: unknown; failure: Error; operation: IntegrationOperation }";
    let connect = &[
        host,
        generation,
        ("transport", "Transport | undefined"),
        ("context", context),
    ];
    surfaces(
        module,
        vec![
            mcp("logAuthenticationSuccess", &[host], "void", "authenticationSucceeded"),
            mcp(
                "handleConnectAuthorization",
                connect,
                "Promise<void>",
                "connectAuthorization",
            ),
            mcp(
                "handleToolAuthorization",
                &[host, generation, ("error", "unknown")],
                "Promise<void>",
                "toolAuthorization",
            ),
            mcp(
                "handleUnauthorizedTool",
                &[host, generation, ("error", "unknown")],
                "Promise<void>",
                "unauthorizedTool",
            ),
            mcp(
                "logAuthenticationFailure",
                &[host, ("error", "unknown")],
                "void",
                "authenticationFailed",
            ),
        ],
    );
}

pub(super) fn connection_catalog(module: &mut Module) {
    link(module, false, &[Type("Tool")], PROTOCOL);
    link_tool_hooks(module);
    link_authorization_hooks(module, false);
    link(module, false, &[Value("ToolRegistry")], TOOLS);
    link(
        module,
        false,
        &[Value("queueCatalog"), Value("listCatalog")],
        "./transport-effects.ts",
    );
    link(
        module,
        false,
        &[Value("registerCatalog"), Value("catalogRows"), Value("bindCatalog")],
        "./registry-batch.ts",
    );
    link(module, false, &[Value("selectRemoteTools")], "./catalog-policy.ts");
    let names: Vec<&str> = TOOL_HOOKS
        .into_iter()
        .chain(AUTHORIZATION_HOOKS)
        .chain([
            "queueCatalog",
            "listCatalog",
            "ToolRegistry",
            "selectRemoteTools",
            "registerCatalog",
            "catalogRows",
            "bindCatalog",
        ])
        .collect();
    hooks(module, &names);
    let host = ("host", "McpConnectionHost");
    let enqueue = &[
        host,
        ("generation", "Client"),
        ("supplied?", "readonly Tool[]"),
        ("callerSignal?", "AbortSignal"),
    ];
    let bridge = &[host, ("publicName", "string"), ("remote", "Tool")];
    surfaces(
        module,
        vec![
            mcp("enqueueToolSync", enqueue, "Promise<void>", "enqueueToolSync"),
            mcp(
                "swapTools",
                &[host, ("remoteTools", "readonly Tool[]")],
                "void",
                "swapTools",
            ),
            mcp(
                "bridgeTool",
                bridge,
                "ToolDefinition<Record<string, JsonValue>>",
                "bridgeTool",
            ),
            mcp(
                "clearTools",
                &[host, ("recordRevision?", "boolean")],
                "void",
                "clearTools",
            ),
            mcp("bumpCatalogRevision", &[host], "void", "bumpCatalogRevision"),
        ],
    );
}
