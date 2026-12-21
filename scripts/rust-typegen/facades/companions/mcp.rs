pub(super) mod client_operation_host;
pub(super) mod connection;

use super::forward::Glue;
use crate::facades::{
    Binding::{Type, Value},
    Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use crate::render::{Argument, Declaration, Item, Type as TsType, literal};

pub(super) fn client_http_client(module: &mut Module) {
    link(
        module,
        false,
        &[Value("SSEClientTransport"), Value("StreamableHTTPClientTransport")],
        "@modelcontextprotocol/client",
    );
    link(module, false, &[Value("mcpSupportError")], "../common/support-error.ts");
    link(
        module,
        false,
        &[Value("requireMcpRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Type("McpHttpClientOptions")], "./api-types.ts");
    link(module, false, &[Value("McpClientConnection")], "./connection.ts");
    link(
        module,
        false,
        &[
            Value("createGuardedMcpFetch"),
            Value("mergeHeaders"),
            Value("snapshotHttpSecurityOptions"),
            Value("validateHttpEndpoint"),
        ],
        "./http-security.ts",
    );
    link(
        module,
        false,
        &[Value("McpConnectionError"), Value("connectionFailureStage")],
        "./result.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("SSEClientTransport"),
            Hook::Value("StreamableHTTPClientTransport"),
            Hook::Value("mcpSupportError"),
            Hook::Value("McpClientConnection"),
            Hook::Value("createGuardedMcpFetch"),
            Hook::Value("mergeHeaders"),
            Hook::Value("snapshotHttpSecurityOptions"),
            Hook::Value("validateHttpEndpoint"),
            Hook::Value("McpConnectionError"),
            Hook::Value("connectionFailureStage"),
        ],
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "createMcpHttpClient",
        "createHttpClient",
        &["Construct an HTTP client without opening the connection yet."],
        Signature::new(
            vec![Parameter::required("options", named("McpHttpClientOptions"))],
            named("McpClientConnection"),
        ),
        "hooks",
        false,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "connectMcpHttp",
        "connectHttpClient",
        &["Construct and fully initialize an HTTP client."],
        Signature::new(
            vec![Parameter::required("options", named("McpHttpClientOptions"))],
            applied("Promise", vec![named("McpClientConnection")]),
        ),
        "hooks",
        true,
    );
}

pub(super) fn client_connection_startup(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("Client"),
            Value("InsufficientScopeError"),
            Value("SSEClientTransport"),
            Value("StreamableHTTPClientTransport"),
            Value("UnauthorizedError"),
        ],
        "@modelcontextprotocol/client",
    );
    link(
        module,
        false,
        &[Value("beginIntegrationOperation"), Value("integrationErrorCode")],
        "../common/integration-operation.ts",
    );
    link(module, false, &[Value("mcpSupportError")], "../common/support-error.ts");
    link(
        module,
        false,
        &[Value("requireMcpRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("handleConnectAuthorization"), Value("logAuthenticationSuccess")],
        "./connection-authorization.ts",
    );
    link(module, false, &[Value("enqueueToolSync")], "./connection-catalog.ts");
    link(module, false, &[Type("McpConnectionHost")], "./connection-host.ts");
    link(module, false, &[Value("protocolState")], "./result.ts");
    link(
        module,
        false,
        &[Value("errorOf"), Value("withAbortTimeout")],
        "./runtime-helpers.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("Client"),
            Hook::Value("InsufficientScopeError"),
            Hook::Value("SSEClientTransport"),
            Hook::Value("StreamableHTTPClientTransport"),
            Hook::Value("UnauthorizedError"),
            Hook::Value("beginIntegrationOperation"),
            Hook::Value("integrationErrorCode"),
            Hook::Value("mcpSupportError"),
            Hook::Value("handleConnectAuthorization"),
            Hook::Value("logAuthenticationSuccess"),
            Hook::Value("enqueueToolSync"),
            Hook::Value("protocolState"),
            Hook::Value("errorOf"),
            Hook::Value("withAbortTimeout"),
        ],
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "connectGeneration",
        "connectGeneration",
        &[],
        Signature::new(
            vec![
                Parameter::required("host", named("McpConnectionHost")),
                Parameter::required("reconnecting", named("boolean")),
            ],
            applied("Promise", vec![named("void")]),
        ),
        "hooks",
        true,
    );
}

pub(super) fn client_http_security(module: &mut Module) {
    link(module, false, &[Value("runMcpTask")], "../internal/effects.ts");
    link(
        module,
        false,
        &[Value("requireMcpRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("McpHttpClientOptions")], "./api-types.ts");
    link(module, false, &[Type("McpFetch")], "./public-types.ts");
    link(
        module,
        false,
        &[
            Value("createAbortTimeoutScope"),
            Value("positiveSafeInteger"),
            Value("timeoutMilliseconds"),
        ],
        "./runtime-helpers.ts",
    );
    link(module, false, &[Value("MCP_CLIENT_DEFAULTS")], "./config.ts");
    struct McpHttpSecurityOptions;
    impl Declaration for McpHttpSecurityOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "McpHttpSecurityOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    field(
                        "allowedOrigins",
                        TsType::Array(Box::new(named("string")), true),
                        true,
                        true,
                        &[],
                    ),
                    field("requireHttps", named("boolean"), true, false, &[]),
                    field("allowPrivateNetwork", named("boolean"), true, false, &[]),
                    field("allowRedirects", named("boolean"), true, false, &[]),
                    field(
                        "validateEndpoint",
                        TsType::Callback(
                            vec![
                                Argument {
                                    rest: false,
                                    name: "url",
                                    optional: false,
                                    ty: named("URL"),
                                },
                                Argument {
                                    rest: false,
                                    name: "signal",
                                    optional: false,
                                    ty: named("AbortSignal"),
                                },
                            ],
                            Box::new(TsType::Union(vec![
                                named("void"),
                                applied("Promise", vec![named("void")]),
                            ])),
                        ),
                        true,
                        true,
                        &[],
                    ),
                    field("maxTransportBytes", named("number"), true, false, &[]),
                    field("timeoutMs", named("number"), true, false, &[]),
                    field("teardownTimeoutMs", named("number"), true, false, &[]),
                ],
            }
        }
    }
    module.item::<McpHttpSecurityOptions>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("runMcpTask"),
            Hook::Value("waitForSettlement"),
            Hook::Value("createAbortTimeoutScope"),
            Hook::Value("positiveSafeInteger"),
            Hook::Value("timeoutMilliseconds"),
            Hook::Alias("defaults", "MCP_CLIENT_DEFAULTS"),
        ],
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "snapshotHttpSecurityOptions",
        "snapshotHttpSecurity",
        &[],
        Signature::new(
            vec![Parameter::required("options", named("McpHttpClientOptions"))],
            named("McpHttpSecurityOptions"),
        ),
        "hooks",
        false,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "validateHttpEndpoint",
        "validateHttpEndpoint",
        &[],
        Signature::new(
            vec![
                Parameter::required("value", TsType::Union(vec![named("string"), named("URL")])),
                Parameter::required("options", named("McpHttpSecurityOptions")),
            ],
            named("URL"),
        ),
        "hooks",
        false,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "createGuardedMcpFetch",
        "guardedHttpFetch",
        &[],
        Signature::new(
            vec![
                Parameter::required("baseFetch", named("McpFetch")),
                Parameter::required("options", named("McpHttpSecurityOptions")),
            ],
            named("McpFetch"),
        ),
        "hooks",
        false,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "mergeHeaders",
        "mergeHttpHeaders",
        &[],
        Signature::new(
            vec![
                Parameter::required(
                    "base",
                    TsType::Indexed(Box::new(named("RequestInit")), Box::new(literal("headers"))),
                ),
                Parameter::required(
                    "extra",
                    TsType::Indexed(Box::new(named("RequestInit")), Box::new(literal("headers"))),
                ),
            ],
            named("Headers"),
        ),
        "hooks",
        false,
    );
}

pub(super) fn runtime(module: &mut Module) {
    use super::runtime::{RuntimeAccessor, json_result};
    crate::companions::mcp::internal_rust_runtime_index::emit_0(module);
    RuntimeAccessor {
        ty: "McpRuntime",
        backend: "McpBackend",
        get: "getMcpRuntime",
        require: "requireMcpRuntime",
        required_methods: &["mcpDispatch", "mcpTask", "mcpJsBridge"],
        error: "The @alvin0/ai-agent-sdk-mcp package requires its Rust runtime",
    }
    .emit(module);
    json_result(module, "mcpDispatch", "requireMcpRuntime", "mcpDispatch", "mcpError");
    super::errors::named_error(module, "mcpError", &["TypeError", "RangeError"]);
}
