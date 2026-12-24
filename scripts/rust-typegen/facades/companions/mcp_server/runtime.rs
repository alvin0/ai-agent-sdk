use super::super::runtime::{SymbolBinding, nested_dispatch, value_dispatch};
use crate::facades::{Binding::Value, Module, applied, link, named};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat, Type};

struct McpServerBridge;
impl Declaration for McpServerBridge {
    fn declaration() -> Item {
        let arg = |name, ty| Argument {
            name,
            ty,
            optional: false,
            rest: false,
        };
        let method = |name, args, result, optional| Member {
            name,
            ty: Type::Callback(args, Box::new(result)),
            optional,
            docs: &[],
            format: if optional {
                MemberFormat::Mutable
            } else {
                MemberFormat::Method
            },
        };
        let operation = || arg("operation", named("string"));
        let input = || arg("input", named("unknown"));
        Item::Interface {
            exported: false,
            name: "McpServerBridge",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                method(
                    "frame",
                    vec![
                        arg("packet", named("string")),
                        arg("limit", named("number")),
                        arg("output", named("boolean")),
                    ],
                    named("string"),
                    false,
                ),
                method("project", vec![arg("packet", named("string"))], named("string"), false),
                method("jsonDescriptorFacts", vec![input()], named("number"), true),
                method(
                    "glue",
                    vec![operation(), input(), arg("hooks", named("unknown"))],
                    named("unknown"),
                    true,
                ),
                method("dispatch", vec![operation(), input()], named("unknown"), false),
                method(
                    "run",
                    vec![
                        operation(),
                        input(),
                        arg(
                            "callbacks",
                            applied(
                                "ReadonlyMap",
                                vec![
                                    named("string"),
                                    Type::Callback(vec![input()], Box::new(named("unknown"))),
                                ],
                            ),
                        ),
                    ],
                    applied("Promise", vec![named("unknown")]),
                    false,
                ),
            ],
        }
    }
}

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    let accessor = "requireMcpServerBridge";
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    module.item::<McpServerBridge>();
    SymbolBinding {
        accessor,
        owner: "ModelAdapter",
        symbol: "@alvin0/ai-agent-sdk/mcp-server-bridge",
        ty: "McpServerBridge",
        missing: "The @alvin0/ai-agent-sdk-mcp-server package requires the core Rust runtime",
        required_method: None,
        reflect: false,
        exported: true,
    }
    .emit(module);
    value_dispatch(module, "serverDispatch", accessor, "dispatch");
    nested_dispatch(
        module,
        "serverGlue",
        accessor,
        "glue",
        "mcpPreferredServer",
        "The @alvin0/ai-agent-sdk-mcp-server package requires Core Rust server glue",
    );
}
