use super::super::forward::Glue;
use crate::facades::{
    Binding::{Type, Value},
    Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat, Type as TsType};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Type("RuntimeAgent")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(
        module,
        false,
        &[Type("SdkLogger"), Type("ToolCatalog")],
        "@alvin0/ai-agent-sdk-core/tools",
    );
    link(
        module,
        false,
        &[Value("createSdkMcpHandler"), Value("createSdkMcpServer")],
        "../server/advanced.ts",
    );
    link(
        module,
        false,
        &[
            Value("attachPreferredState"),
            Value("copyPreferredState"),
            Value("MCP_WEB_SERVER_FACTORY"),
        ],
        "../common/preferred-state.ts",
    );
    link(module, false, &[Value("MCP_SERVER_DEFAULTS")], "../common/config.ts");
    link(module, false, &[Value("serverGlue")], "../common/rust.ts");
    struct McpServerDefinition;
    impl Declaration for McpServerDefinition {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "McpServerDefinition",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    field("id", named("string"), true, false, &[]),
                    field("logger", named("SdkLogger"), true, true, &[]),
                    field("tools", named("ToolCatalog"), true, true, &[]),
                    field(
                        "agents",
                        applied(
                            "Readonly",
                            vec![applied("Record", vec![named("string"), named("RuntimeAgent")])],
                        ),
                        true,
                        true,
                        &[],
                    ),
                    field("maxRequestBytes", named("number"), true, true, &[]),
                    field("maxResponseBytes", named("number"), true, true, &[]),
                ],
            }
        }
    }
    module.item::<McpServerDefinition>();
    struct McpWebServer;
    impl Declaration for McpWebServer {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "McpWebServer",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![Member {
                    name: "handle",
                    ty: TsType::Callback(
                        vec![
                            Argument {
                                rest: false,
                                name: "request",
                                optional: false,
                                ty: named("Request"),
                            },
                            Argument {
                                rest: false,
                                name: "options",
                                optional: true,
                                ty: TsType::Object(vec![field("signal", named("AbortSignal"), true, true, &[])]),
                            },
                        ],
                        Box::new(applied("Promise", vec![named("Response")])),
                    ),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                }],
            }
        }
    }
    module.item::<McpWebServer>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("createSdkMcpHandler"),
            Hook::Value("createSdkMcpServer"),
            Hook::Value("attachPreferredState"),
            Hook::Value("copyPreferredState"),
            Hook::Value("MCP_WEB_SERVER_FACTORY"),
            Hook::Value("MCP_SERVER_DEFAULTS"),
        ],
    );
    Glue::Function("serverGlue").emit(
        module,
        "createMcpServer",
        "mcpPreferredServer",
        &["Capture one inert Web-standard server definition; each handle call owns its request resources."],
        Signature::new(
            vec![Parameter::required("definition", named("McpServerDefinition"))],
            named("McpWebServer"),
        ),
        "hooks",
        false,
    );
}
