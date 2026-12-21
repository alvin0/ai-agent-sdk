use super::super::handles::{self, PacketClass, PacketKind, PacketMethod, PacketTag};
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, applied, field, hooks, link, named,
};
use crate::render::{Argument, Generic, Member, MemberFormat, Type as TsType};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    for (path, values) in [
        ("./transport-effects.ts", vec![Value("callClient")]),
        ("../internal/effects.ts", vec![Value("runMcpTask")]),
        ("./connection-startup.ts", vec![Value("connectGeneration")]),
        ("./connection-policy.ts", vec![Value("createMcpPolicy")]),
        ("../internal/rust-runtime/index.ts", vec![Value("requireMcpRuntime")]),
        (
            "./connection-catalog.ts",
            vec![Value("enqueueToolSync"), Value("clearTools")],
        ),
        (
            "@modelcontextprotocol/client",
            vec![Value("StreamableHTTPClientTransport")],
        ),
    ] {
        link(module, false, &values, path);
    }
    module.star("./public-types.ts");
    link(module, false, &[Type("McpProtocolClient")], "./public-types.ts");
    link(
        module,
        false,
        &[
            Value("ToolRegistry"),
            Type("ToolCatalog"),
            Type("ToolCatalogSnapshot"),
            Type("ToolSource"),
            Type("ToolSourceSnapshotOptions"),
        ],
        "@alvin0/ai-agent-sdk-core/tools",
    );
    link(
        module,
        false,
        &[Value("beginIntegrationOperation"), Value("integrationErrorCode")],
        "../common/integration-operation.ts",
    );
    link(module, false, &[Value("mcpSupportError")], "../common/support-error.ts");
    link(module, false, &[Value("executeMcpClosePlan")], "./close.ts");
    super::super::projection::alias_import(module, "MCP_CLIENT_DEFAULTS", "defaults", "./config.ts");
    link(
        module,
        false,
        &[
            Value("assertServerName"),
            Value("errorOf"),
            Value("McpOperationTimeoutError"),
            Value("positiveSafeInteger"),
            Value("resolveMcpReconnectOptions"),
            Value("snapshotLifecycleOptions"),
            Value("snapshotToolFilter"),
            Value("timeoutMilliseconds"),
            Value("withAbortTimeout"),
        ],
        "./runtime-helpers.ts",
    );
    link(
        module,
        false,
        &[
            Type("McpClientLifecycleOptions"),
            Type("McpClientRuntimeOptions"),
            Type("McpClientState"),
            Type("McpCloseReport"),
            Type("McpOAuthCallbackOptions"),
            Type("McpTransportFactory"),
        ],
        "./api-types.ts",
    );
    module.star("./api-types.ts");
    link(
        module,
        true,
        &[Value("McpConnectionError"), Value("McpRemoteToolError")],
        "./result.ts",
    );
    link(
        module,
        true,
        &[Value("resolveMcpReconnectOptions")],
        "./runtime-helpers.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "callClient",
            "defaults",
            "ToolRegistry",
            "StreamableHTTPClientTransport",
            "McpOperationTimeoutError",
            "runMcpTask",
            "beginIntegrationOperation",
            "integrationErrorCode",
            "mcpSupportError",
            "executeMcpClosePlan",
            "enqueueToolSync",
            "clearTools",
            "createMcpPolicy",
            "connectGeneration",
            "assertServerName",
            "errorOf",
            "positiveSafeInteger",
            "resolveMcpReconnectOptions",
            "snapshotLifecycleOptions",
            "snapshotToolFilter",
            "timeoutMilliseconds",
            "withAbortTimeout",
        ],
    );
    handles::receiver_bridge(module, "connection", "requireMcpRuntime", "mcpJsBridge", "hooks");
    class(module);
}

fn promise(ty: &'static str) -> TsType {
    applied("Promise", vec![named(ty)])
}

fn method(name: &'static str, params: Vec<Parameter>, result: TsType) -> PacketMethod {
    PacketMethod {
        name,
        operation: name,
        signature: Signature::new(params, result),
        overloads: vec![],
        getter: false,
        comments: &[],
    }
}

fn client(types: &[&'static str], client: &'static str) -> Signature {
    let arg = |name, ty| Argument {
        name,
        ty: named(ty),
        optional: false,
        rest: false,
    };
    Signature {
        generic: types
            .iter()
            .map(|&name| Generic {
                name,
                constraint: None,
                default: None,
            })
            .collect(),
        params: vec![Parameter::required(
            "operation",
            TsType::Callback(
                vec![arg("client", client), arg("signal", "AbortSignal")],
                Box::new(promise("T")),
            ),
        )],
        result: promise("T"),
    }
}

fn class(module: &mut Module) {
    let signal = || {
        Parameter::optional(
            "options",
            TsType::Object(vec![field("signal", named("AbortSignal"), true, true, &[])]),
        )
    };
    let mut state = method("state", vec![], named("McpClientState"));
    state.getter = true;
    let with_client = PacketMethod {
        name: "withClient",
        operation: "withClient",
        signature: client(&["T"], "McpProtocolClient"),
        overloads: vec![
            client(&["T"], "McpProtocolClient"),
            client(&["TClient", "T"], "TClient"),
        ],
        getter: false,
        comments: &[],
    };
    PacketClass {
        name: "McpClientConnection",
        contract: "ToolSource",
        comments: &["Owns one MCP server connection and its stable tool catalog across generations."],
        entry: "connection",
        tags: &[
            PacketTag::Text("kind", "tool-source", true),
            PacketTag::Number("apiVersion", 1),
        ],
        packet: PacketKind::Receiver,
        fields: vec![
            field("id", named("string"), true, false, &[]),
            field("serverName", named("string"), true, false, &[]),
            field("tools", named("ToolCatalog"), true, false, &[]),
            Member {
                name: "options",
                ty: named("McpClientLifecycleOptions"),
                optional: false,
                format: MemberFormat::PrivateReadonly,
                docs: &[],
            },
        ],
        constructor: handles::constructor(vec![
            Parameter::required("options", named("McpClientLifecycleOptions")),
            Parameter::required("transportFactory", named("McpTransportFactory")),
            Parameter::defaulted("runtime", named("McpClientRuntimeOptions"), DefaultValue::EmptyObject),
        ]),
        methods: vec![
            state,
            method(
                "snapshot",
                vec![Parameter::required("options", named("ToolSourceSnapshotOptions"))],
                named("ToolCatalogSnapshot"),
            ),
            with_client,
            method("connect", vec![], promise("void")),
            method("refreshTools", vec![signal()], promise("void")),
            method(
                "finishOAuth",
                vec![
                    Parameter::required("callbackParams", named("URLSearchParams")),
                    Parameter::required("options", named("McpOAuthCallbackOptions")),
                ],
                promise("void"),
            ),
            method("close", vec![], promise("void")),
            method("closeWithReport", vec![signal()], promise("McpCloseReport")),
        ],
    }
    .emit(module);
}
