pub(super) mod preferred_server;
pub(super) mod runtime;

use super::forward::Glue;
use crate::facades::{
    Binding::{Type, Value},
    Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use crate::render::{Declaration, Generic, Item, Member, MemberFormat, Type as TsType};

pub(super) fn server_advanced_calls(module: &mut Module) {
    link(
        module,
        false,
        &[Value("toolEffect"), Value("toolHooks")],
        "./prepared-tool.ts",
    );
    link(
        module,
        false,
        &[Value("isJsonValue"), Value("ToolCallId"), Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("dispatchToolCall")],
        "@alvin0/ai-agent-sdk-core/tools",
    );
    link(
        module,
        false,
        &[Type("CallToolResult"), Type("ServerContext")],
        "@modelcontextprotocol/server",
    );
    link(module, false, &[Value("MCP_SERVER_DEFAULTS")], "../common/config.ts");
    link(
        module,
        false,
        &[
            Value("beginIntegrationOperation"),
            Value("integrationErrorCode"),
            Type("McpServerIntegrationFamily"),
        ],
        "../common/integration-operation.ts",
    );
    link(
        module,
        false,
        &[Type("PreferredServerAgent")],
        "../common/preferred-state.ts",
    );
    link(
        module,
        false,
        &[Value("requireMcpServerBridge"), Value("serverGlue")],
        "../common/rust.ts",
    );
    link(
        module,
        false,
        &[Type("SdkMcpRequestContext")],
        "../common/server-public-types.ts",
    );
    link(
        module,
        false,
        &[Type("SdkMcpServerOptions"), Type("McpAgentTool")],
        "./advanced-types.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("MCP_SERVER_DEFAULTS"),
            Hook::Value("ToolCallId"),
            Hook::Value("isJsonValue"),
            Hook::Value("dispatchToolCall"),
            Hook::Value("waitForSettlement"),
            Hook::Value("requireMcpServerBridge"),
            Hook::Value("beginIntegrationOperation"),
            Hook::Value("integrationErrorCode"),
        ],
    );
    Glue::Function("serverGlue").emit(
        module,
        "serverFamily",
        "mcpServerFamily",
        &[],
        Signature::new(
            vec![Parameter::required("options", named("SdkMcpServerOptions"))],
            named("McpServerIntegrationFamily"),
        ),
        "hooks",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "callRuntimeAgent",
        "mcpCallRuntimeAgent",
        &[],
        Signature::new(
            vec![
                Parameter::required("options", named("SdkMcpServerOptions")),
                Parameter::required(
                    "definition",
                    TsType::Object(vec![
                        field("name", named("string"), false, false, &[]),
                        field("agent", named("PreferredServerAgent"), false, false, &[]),
                    ]),
                ),
                Parameter::required(
                    "args",
                    TsType::Object(vec![field("input", named("string"), false, false, &[])]),
                ),
                Parameter::required("context", named("ServerContext")),
            ],
            applied("Promise", vec![named("CallToolResult")]),
        ),
        "hooks",
        false,
    );
    Glue::Function("toolEffect").emit(
        module,
        "callSdkTool",
        "mcpCallTool",
        &[],
        Signature::new(
            vec![
                Parameter::required("options", named("SdkMcpServerOptions")),
                Parameter::required("toolName", named("string")),
                Parameter::required("args", applied("Record", vec![named("string"), named("unknown")])),
                Parameter::required("context", named("ServerContext")),
            ],
            applied("Promise", vec![named("CallToolResult")]),
        ),
        "toolHooks(options, hooks)",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "callAgent",
        "mcpCallSession",
        &[],
        Signature::new(
            vec![
                Parameter::required("options", named("SdkMcpServerOptions")),
                Parameter::required(
                    "invocation",
                    TsType::Object(vec![
                        field("definition", named("McpAgentTool"), false, false, &[]),
                        field("request", named("SdkMcpRequestContext"), false, false, &[]),
                    ]),
                ),
                Parameter::required(
                    "args",
                    TsType::Object(vec![
                        field("input", named("string"), false, false, &[]),
                        field("conversationId", named("string"), false, true, &[]),
                    ]),
                ),
                Parameter::required("context", named("ServerContext")),
            ],
            applied("Promise", vec![named("CallToolResult")]),
        ),
        "hooks",
        false,
    );
}

pub(super) fn server_advanced_support(module: &mut Module) {
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("MCP_SERVER_DEFAULTS")], "../common/config.ts");
    link(module, false, &[Value("serverGlue")], "../common/rust.ts");
    link(module, false, &[Type("SdkMcpServerOptions")], "./advanced-types.ts");
    struct ResolvedMcpServerLimits;
    impl Declaration for ResolvedMcpServerLimits {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "ResolvedMcpServerLimits",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    field("maxExports", named("number"), true, false, &[]),
                    field("maxDefinitionBytes", named("number"), true, false, &[]),
                    field("maxInputBytes", named("number"), true, false, &[]),
                    field("maxOutputBytes", named("number"), true, false, &[]),
                    field("operationTimeoutMs", named("number"), true, false, &[]),
                    field("teardownTimeoutMs", named("number"), true, false, &[]),
                    field("observerTimeoutMs", named("number"), true, false, &[]),
                ],
            }
        }
    }
    module.item::<ResolvedMcpServerLimits>();
    emit_hooks(
        module,
        "hooks",
        &[Hook::Value("MCP_SERVER_DEFAULTS"), Hook::Value("waitForSettlement")],
    );
    Glue::Function("serverGlue").emit(
        module,
        "assertIdentity",
        "mcpServerIdentity",
        &[],
        Signature::new(
            vec![
                Parameter::required("value", named("string")),
                Parameter::required("field", named("string")),
            ],
            named("void"),
        ),
        "hooks",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "resolveLimits",
        "mcpServerLimits",
        &[],
        Signature::new(
            vec![Parameter::required("options", named("SdkMcpServerOptions"))],
            named("ResolvedMcpServerLimits"),
        ),
        "hooks",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "serializedBytes",
        "mcpServerBytes",
        &[],
        Signature::new(vec![Parameter::required("value", named("unknown"))], named("number")),
        "hooks",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "createOperationScope",
        "mcpServerOperationScope",
        &[],
        Signature::new(
            vec![
                Parameter::required("parent", named("AbortSignal")),
                Parameter::required("timeoutMs", named("number")),
            ],
            TsType::Object(vec![
                field("signal", named("AbortSignal"), true, false, &[]),
                Member {
                    name: "dispose",
                    ty: TsType::Callback(vec![], Box::new(named("void"))),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                },
            ]),
        ),
        "hooks",
        false,
    );
    Glue::Function("serverGlue").emit(
        module,
        "raceWithSignal",
        "mcpServerRace",
        &[],
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("pending", applied("Promise", vec![named("T")])),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required("teardownTimeoutMs", named("number")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        "hooks",
        false,
    );
}
