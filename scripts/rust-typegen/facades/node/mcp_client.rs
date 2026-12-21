use super::runtime::sdk_glue;
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, applied, link, named,
    },
    render::{Declaration, Item},
};

struct Connection;
impl Declaration for Connection {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "McpStdioConnection",
            docs: &["Stdio-specialized alias retained so normal Node recipes name their transport."],
            generic: vec![],
            bases: vec![named("McpClientConnection")],
            members: vec![],
        }
    }
}

struct Options;
impl Declaration for Options {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "McpStdioClientOptions",
            docs: &[],
            generic: vec![],
            bases: vec![named("McpClientLifecycleOptions"), named("StdioServerParameters")],
            members: vec![],
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    module.module_docs(&["Node-only MCP stdio client transport."]);
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("StdioClientTransport"), Type("StdioServerParameters")],
        "@modelcontextprotocol/client/stdio",
    );
    let mcp = "@alvin0/ai-agent-sdk-mcp/client";
    link(
        module,
        false,
        &[
            Value("McpConnectionError"),
            Value("McpClientConnection"),
            Type("McpClientLifecycleOptions"),
        ],
        mcp,
    );
    link(module, true, &[Value("McpConnectionError")], mcp);
    link(module, true, &[Type("McpCloseReport")], mcp);
    module.item::<Connection>();
    module.item::<Options>();
    sdk_glue(module, "mcp-node", false, false);
    hooks(
        module,
        "hooks",
        &[
            Capability::Binding("McpConnectionError"),
            Capability::Binding("McpClientConnection"),
            Capability::Binding("StdioClientTransport"),
        ],
    );
    for (name, operation, comments, result) in [
        (
            "createMcpStdioClient",
            "mcpStdioCreate",
            &["Construct a supervised stdio client without spawning the child yet."][..],
            named("McpStdioConnection"),
        ),
        (
            "connectMcpStdio",
            "mcpStdioConnect",
            &["Spawn, negotiate, discover tools, and return a ready stdio client."][..],
            applied("Promise", vec![named("McpStdioConnection")]),
        ),
    ] {
        Forward {
            name,
            comments,
            signature: Signature::new(
                vec![Parameter::required("options", named("McpStdioClientOptions"))],
                result,
            ),
            exported: true,
            asynchronous: name == "connectMcpStdio",
            dispatch: Dispatch {
                entry: "nodeGlue",
                operation,
                packet: Packet::Array(vec![Argument::Binding("options")]),
                hooks: Hooks::Named("hooks"),
                tail: vec![],
            },
            result: ResultShape::Value,
        }
        .emit(module);
    }
}
