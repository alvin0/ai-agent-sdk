use super::{
    Binding::{Type, Value},
    Module, link,
};

use crate::companions::{sandbox::index as sandbox_types, testkit::index as testkit_types};
use crate::facades::quote;

macro_rules! links {
    ($module:ident;) => {};
    ($module:ident; $path:literal => [$($binding:expr),* $(,)?], $($rest:tt)*) => {
        link($module, true, &[$($binding),*], $path);
        links!($module; $($rest)*);
    };
    ($module:ident; $path:literal => [$($value:literal),+ $(,)?]; $schema:path, $($rest:tt)*) => {
        mixed($module, $path, &[$($value),+], $schema);
        links!($module; $($rest)*);
    };
    ($module:ident; $schema:path, $($rest:tt)*) => {
        $schema($module);
        links!($module; $($rest)*);
    };
}

macro_rules! barrel {
    ($name:ident, [$($doc:literal),* $(,)?], {$($links:tt)*}) => {
        pub(super) fn $name(module: &mut Module) {
            module.module_docs(&[$($doc),*]);
            links!(module; $($links)*);
        }
    };
}

fn mixed(module: &mut Module, path: &str, values: &[&str], types: fn(&mut Module)) {
    module.line("export {");
    for value in values {
        module.line(&format!("  {value},"));
    }
    types(module);
    module.line(&format!("}} from {}", quote(path)));
}

barrel!(a2a_index, [], {
    "./client.ts" => [],
    "./server.ts" => [],
});

barrel!(a2a_server, [], {
    "./server/executor.ts" => [Value("DefinedAgentA2AExecutor")],
    "./server/types.ts" => [Type("DefinedAgentA2AExecutorOptions"), Type("A2ADisposeReport")],
    "./server/agent-card.ts" => [Value("createAgentCardFromDefinition"), Type("AgentCardFromDefinitionOptions")],
    "./server/factory.ts" => [Value("createDefinedAgentA2AServer")],
    "./server/factory.ts" => [Type("DefinedAgentA2AServerOptions"), Type("DefinedAgentA2AServer")],
    "@a2a-js/sdk/server" => [
        Value("AgentEvent"),
        Value("DefaultExecutionEventBus"),
        Value("DefaultExecutionEventBusManager"),
        Value("DefaultRequestHandler"),
        Value("InMemoryTaskStore"),
        Value("JsonRpcTransportHandler"),
        Value("ServerCallContext"),
        Type("AgentExecutor"),
        Type("ExecutionEventBus"),
        Type("RequestContext"),
        Type("TaskStore"),
    ],
    "@a2a-js/sdk" => [
        Value("A2A_PROTOCOL_VERSION"),
        Value("Role"),
        Value("TaskState"),
        Type("AgentCard"),
        Type("Message"),
        Type("Part"),
        Type("Task"),
    ],
});

barrel!(code_mode_index, [], {
    "./types.ts" => [
        Value("DEFAULT_CODE_MODE_LIMITS"),
        Type("CodeModeBridge"),
        Type("CodeModeError"),
        Type("CodeModeExecutor"),
        Type("CodeModeLimits"),
        Type("CodeModeRequest"),
        Type("CodeModeRunResult"),
    ],
    "./tool.ts" => [
        Value("createCodeModeTool"),
        Value("resolveCodeModeLimits"),
        Value("DEFAULT_CODE_MODE_TOOL_NAME"),
        Type("CodeModeToolOptions"),
    ],
    "./render-types.ts" => [Value("renderCodeModeTypes")],
    "./normalize.ts" => [Value("normalizeCode")],
    "./provider.ts" => [Value("codeMode")],
    "./mcp.ts" => [Value("experimentalMcpCodeTools"), Type("ExperimentalMcpCodeOptions")],
});

barrel!(mcp_client, [], {
    "./client/connection.ts" => [],
    "./client/http-client.ts" => [],
});

barrel!(mcp_client_connection, [], {
    "./protocol-client-host.ts" => [],
});

barrel!(mcp_index, [], {
    "./client.ts" => [],
});

barrel!(mcp_server, ["Optional-peer compatibility route. Install @alvin0/ai-agent-sdk-mcp-server to use it."], {
    "@alvin0/ai-agent-sdk-mcp-server" => [],
});

barrel!(mcp_server_index, [], {
    "./server/advanced.ts" => [],
    "./preferred/server.ts" => [Value("createMcpServer"), Type("McpServerDefinition"), Type("McpWebServer")],
});

barrel!(sandbox_index, [
    "Universal sandbox contract: the file-effect vocabulary, per-call policy",
    "resolution, the writable-root algebra both enforcement layers share, and the",
    "classification rules that keep a broken sandbox from reading as a denied",
    "command. It holds no platform code and imports nothing.",
], {
    "./approval.ts" => [
        "approveSandboxEscalation",
        "isSandboxApproval",
        "isSandboxApprovalSpent",
        "requireSandboxApproval",
    ]; sandbox_types::emit_0,
    "./exec.ts" => [
        "classifyExec",
        "DEFAULT_EXEC_OUTCOMES",
        "splitCommands",
        "tokenizeScript",
    ]; sandbox_types::emit_1,
    "./entries.ts" => [
        "accessFor",
        "entriesWithin",
        "orderEntries",
    ]; sandbox_types::emit_2,
    "./errors.ts" => [Value("SandboxDeniedError"), Value("SandboxPolicyError"), Value("SandboxUnavailableError")],
    "./fence.ts" => [Value("createFsFence")],
    "./mode.ts" => [
        Value("isConfinedMode"),
        Value("isSandboxMode"),
        Value("modeAuthority"),
        Value("SANDBOX_MODES"),
    ],
    "./network.ts" => [
        Value("isNetworkMode"),
        Value("narrowNetwork"),
        Value("networkAuthority"),
        Value("NETWORK_MODES"),
    ],
    sandbox_types::emit_3,
    sandbox_types::emit_4,
    "./path.ts" => [
        Value("ancestorPaths"),
        Value("containsPath"),
        Value("dedupeRoots"),
        Value("detectFlavor"),
        Value("isAbsolutePath"),
        Value("joinPath"),
        Value("normalizePath"),
        Value("parentPath"),
        Value("pathDepth"),
        Value("pathSegments"),
        Value("samePath"),
    ],
    sandbox_types::emit_5,
    "./classify.ts" => [
        "annotateStderr",
        "classifyOutcome",
    ]; sandbox_types::emit_6,
    "./policy.ts" => [Value("confiningPolicy"), Value("narrowPolicy"), Value("resolveSandboxPolicy")],
    sandbox_types::emit_7,
    sandbox_types::emit_8,
    "./roots.ts" => [
        Value("accessInLayers"),
        Value("BASELINE_ACCESS"),
        Value("grantLayers"),
        Value("PROTECTED_SUBPATHS"),
        Value("unreadablePaths"),
        Value("writableRoots"),
    ],
    sandbox_types::emit_9,
    "./resources.ts" => [Value("breachedLimit"), Value("hasResourceLimits")],
    sandbox_types::emit_10,
    "./violation.ts" => [Value("sandboxViolation")],
    sandbox_types::emit_11,
});

barrel!(testkit_index, ["Framework-independent development conformance suites."], {
    "./provider/runner.ts" => [Value("ProviderConformanceError"), Value("runProviderConformanceSuite")],
    "./provider/copilot/index.ts" => [
        Value("COPILOT_CHAT_COMPLETIONS_FRAMES"),
        Value("COPILOT_CONFORMANCE_API_TOKEN"),
        Value("COPILOT_CONFORMANCE_GITHUB_TOKEN"),
        Value("COPILOT_CONFORMANCE_MODEL"),
        Value("COPILOT_CONFORMANCE_REGISTRY"),
        Value("COPILOT_CONFORMANCE_TEXT"),
        Value("COPILOT_GENERATION_RUNS"),
        Value("COPILOT_RESPONSES_FRAMES"),
        Value("COPILOT_TOKEN_EXCHANGE_PATH"),
        Value("withCopilotTokenExchange"),
    ],
    testkit_types::emit_0,
    "./provider/embedding/index.ts" => [
        Value("EMBEDDING_CONFORMANCE_CHECK_IDS"),
        Value("EMBEDDING_CONFORMANCE_DEFAULTS"),
        Value("EMBEDDING_CONFORMANCE_SCENARIOS"),
        Value("collectEmbeddingConformanceChecks"),
        Value("embeddingConformanceInputs"),
        Value("runEmbeddingConformanceSuite"),
    ],
    testkit_types::emit_1,
    "./provider/registry.ts" => [Value("PROVIDER_CONFORMANCE_REGISTRY")],
    testkit_types::emit_2,
    testkit_types::emit_3,
});

barrel!(testkit_provider_embedding_index, [
    "The embedding extension of the provider conformance harness.",
    "",
    "@module ai-agent-sdk/testkit/provider/embedding",
], {
    "./config.ts" => [Value("EMBEDDING_CONFORMANCE_DEFAULTS"), Value("embeddingConformanceInputs")],
    "./runner.ts" => [Value("collectEmbeddingConformanceChecks"), Value("runEmbeddingConformanceSuite")],
    "./types.ts" => [Value("EMBEDDING_CONFORMANCE_CHECK_IDS"), Value("EMBEDDING_CONFORMANCE_SCENARIOS")],
    "./types.ts" => [
        Type("EmbeddingConformanceCase"),
        Type("EmbeddingConformanceCaseInput"),
        Type("EmbeddingConformanceCheckId"),
        Type("EmbeddingConformanceControl"),
        Type("EmbeddingConformanceControlSnapshot"),
        Type("EmbeddingConformanceDispatch"),
        Type("EmbeddingConformanceFixture"),
        Type("EmbeddingConformanceScenario"),
    ],
});
