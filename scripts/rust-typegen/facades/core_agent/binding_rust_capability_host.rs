use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Generic, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[DefinedAgent]] from "../define/definition.ts");
    ts_link!(module, mixed [[ToolRegistry], [type ToolCatalog]] from "../tool/registry.ts");
    ts_link!(module, type_only [[ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, type_only [[ManagedAgentRole], [ManagedAgentTeamOptions]] from "./managed-types.ts");
    ts_link!(module, mixed [[teamSurfacePolicy as policy]] from "./rust-surface.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct Tool;
    impl Declaration for Tool {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Tool",
                docs: &[],
                generic: vec![],
                ty: applied("ToolDefinition", vec![named("any")]),
            }
        }
    }
    module.item::<Tool>();
    struct Options;
    impl Declaration for Options {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Options",
                docs: &[],
                generic: vec![],
                ty: named("ManagedAgentTeamOptions"),
            }
        }
    }
    module.item::<Options>();
    struct Depth;
    impl Declaration for Depth {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Depth",
                docs: &[],
                generic: vec![],
                ty: applied(
                    "Pick",
                    vec![
                        named("Options"),
                        Type::Union(vec![
                            crate::render::literal("depth"),
                            crate::render::literal("maxDepth"),
                        ]),
                    ],
                ),
            }
        }
    }
    module.item::<Depth>();
    struct Supplied;
    impl Declaration for Supplied {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Supplied",
                docs: &[],
                generic: vec![],
                ty: Type::Indexed(
                    Box::new(named("Options")),
                    Box::new(crate::render::literal("workerSessionOptions")),
                ),
            }
        }
    }
    module.item::<Supplied>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Arrow,
        vec![Capability::Binding("ToolRegistry"), Capability::Binding("policy")],
    );
    emit_forward(
        module,
        Forward {
            name: "depthFacts",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("Depth"))],
                generic: vec![],
                result: Type::Object(vec![
                    Member {
                        name: "depth",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![named("number"), named("null"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "maxDepth",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![named("number"), named("null"), named("undefined")]),
                        docs: &[],
                    },
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamCapabilities"),
                Slot::Packet(&[Slot::Label("depth"), Slot::Value("options")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "selectDepth",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("tools", Type::Array(Box::new(named("T")), true)),
                    Parameter::required("options", named("Depth")),
                    Parameter::required("child", named("boolean")),
                ],
                generic: vec![Generic {
                    name: "T",
                    constraint: Some(Type::Object(vec![Member {
                        name: "name",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    }])),
                    default: None,
                }],
                result: Type::Array(Box::new(named("T")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamCapabilities"),
                Slot::Packet(&[
                    Slot::Label("select"),
                    Slot::Value("tools"),
                    Slot::Value("options"),
                    Slot::Value("child"),
                ]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "listTools",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required(
                    "tools",
                    Type::Union(vec![
                        named("ToolCatalog"),
                        Type::Array(Box::new(named("Tool")), true),
                        named("undefined"),
                    ]),
                )],
                generic: vec![],
                result: Type::Array(Box::new(named("Tool")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamCapabilities"),
                Slot::Packet(&[Slot::Label("list"), Slot::Value("tools")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "codeMode",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("Options"))],
                generic: vec![],
                result: Type::Indexed(
                    Box::new(named("DefinedAgent")),
                    Box::new(crate::render::literal("experimentalCodeMode")),
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamCapabilities"),
                Slot::Packet(&[Slot::Label("code"), Slot::Value("options")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "workerTools",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("options", named("Options")),
                    Parameter::required("supplied", named("Supplied")),
                    Parameter::optional("definition", named("DefinedAgent")),
                    Parameter::optional("role", named("ManagedAgentRole")),
                ],
                generic: vec![],
                result: named("ToolRegistry"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamCapabilities"),
                Slot::Packet(&[
                    Slot::Label("worker"),
                    Slot::Value("options"),
                    Slot::Value("supplied"),
                    Slot::Value("definition"),
                    Slot::Value("role"),
                ]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
