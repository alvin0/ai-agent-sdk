//! mcp-node-server facades: operation evidence, the reported close and the stdio and node:http
//! hosts (`bridge().glue('mcpNodeServer')`).

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Surface, hooks, surfaces};
use super::codex_surface::{comment, verbatim};

fn glue(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("bridge", "glue")
        .operation("mcpNodeServer")
}

pub(super) fn evidence(module: &mut Module) {
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(module, false, &[Value("bridge")], "../internal/bridge.ts");
    verbatim(
        module,
        "type OperationName = 'request' | 'close'
interface Phase {
  success(): void
  fail(code?: string): void
  abort(): void
}",
    );
    hooks(module, &["bridge"]);
    let begin = &[("logger", "SdkLogger | undefined"), ("operation", "OperationName")];
    let child = &[("logger", "SdkLogger | undefined"), ("scope", "string")];
    surfaces(
        module,
        vec![
            glue(
                "beginStdioServerOperation",
                begin,
                "Phase & { attempt(number: number): Phase }",
                "beginOperation",
            ),
            glue("safeChildLogger", child, "SdkLogger | undefined", "safeChildLogger"),
        ],
    );
}

pub(super) fn close(module: &mut Module) {
    link(
        module,
        false,
        &[Type("SupportSafeError")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(module, false, &[Value("bridge")], "../internal/bridge.ts");
    link(
        module,
        false,
        &[Type("ObservedStdioTransport")],
        "./observed-transport.ts",
    );
    verbatim(
        module,
        "export interface McpNodeServerCloseReport {
  readonly state: 'closed'
  readonly deadlineReached: boolean
  readonly unsettledRequests: number
  readonly error?: SupportSafeError
}

interface Closeable { close(): Promise<void> }",
    );
    hooks(module, &["bridge"]);
    let params = &[
        ("handle", "Closeable"),
        ("transport", "ObservedStdioTransport"),
        ("closeTimeoutMs", "number"),
        ("logger?", "SdkLogger"),
    ];
    let result = "(options?: { readonly signal?: AbortSignal }) => Promise<McpNodeServerCloseReport>";
    glue("createReportedServerClose", params, result, "reportedClose").emit(module);
}

pub(super) fn index(module: &mut Module) {
    comment(module, &["Node-only MCP stdio and node:http server hosts."], 0);
    let stdio = [
        Value("StdioServerTransport"),
        Value("serveStdio"),
        Type("ServeStdioOptions"),
        Type("StdioServerHandle"),
    ];
    link(module, false, &stdio, "@modelcontextprotocol/server/stdio");
    let node = [
        Value("hostHeaderValidation"),
        Value("localhostHostValidation"),
        Value("localhostOriginValidation"),
        Value("originValidation"),
        Value("toNodeHandler"),
        Type("NodeMcpRequestHandler"),
        Type("ToNodeHandlerOptions"),
    ];
    link(module, false, &node, "@modelcontextprotocol/node");
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    let server = [
        Value("createSdkMcpServer"),
        Type("McpWebServer"),
        Type("SdkMcpServerOptions"),
    ];
    link(module, false, &server, "@alvin0/ai-agent-sdk-mcp-server");
    link(module, false, &[Type("McpNodeServerCloseReport")], "./server/close.ts");
    link(
        module,
        false,
        &[Value("ObservedStdioTransport")],
        "./server/observed-transport.ts",
    );
    link(
        module,
        false,
        &[Value("MCP_NODE_SERVER_DEFAULTS")],
        "./server/config.ts",
    );
    link(module, false, &[Value("bridge")], "./internal/bridge.ts");
    verbatim(
        module,
        "export {
  createMcpServer, type McpServerDefinition, type McpWebServer,
} from '@alvin0/ai-agent-sdk-mcp-server'
export type { NodeMcpRequestHandler, ToNodeHandlerOptions }
export {
  hostHeaderValidation, localhostHostValidation, localhostOriginValidation,
  originValidation, toNodeHandler,
}
export type { McpNodeServerCloseReport }

export interface McpNodeServerHandle {
  close(options?: { readonly signal?: AbortSignal }): Promise<McpNodeServerCloseReport>
}",
    );
    hooks(
        module,
        &[
            "bridge",
            "serveStdio",
            "createSdkMcpServer",
            "MCP_NODE_SERVER_DEFAULTS",
            "StdioServerTransport",
            "ObservedStdioTransport",
            "toNodeHandler",
        ],
    );
    let sdk = &[
        ("options", "SdkMcpServerOptions"),
        ("serveOptions?", "ServeStdioOptions"),
    ];
    let serve = &[
        ("server", "McpWebServer"),
        (
            "options?",
            "{ readonly closeTimeoutMs?: number; readonly logger?: SdkLogger }",
        ),
    ];
    surfaces(
        module,
        vec![
            glue("serveSdkMcpStdio", sdk, "StdioServerHandle", "serveSdkStdio")
                .docs(&["Existing advanced stdio server entry, retained on the dedicated server package."]),
            glue("serveMcpStdio", serve, "McpNodeServerHandle", "serveStdio")
                .docs(&["Host a preferred inert server over stdio and expose bounded, idempotent cleanup evidence."]),
            glue(
                "toNodeMcpHandler",
                &[("server", "McpWebServer")],
                "NodeMcpRequestHandler",
                "nodeHandler",
            )
            .docs(&["Adapt a preferred Web-standard server for node:http, Express, or Fastify."]),
        ],
    );
}
