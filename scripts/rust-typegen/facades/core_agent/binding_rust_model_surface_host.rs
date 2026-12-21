use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[markControl]] from "../tool/generated-control.ts");
    ts_link!(module, mixed [[defineTool]] from "../tool/definition.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, type_only [[TeamPort]] from "./contracts.ts");
    ts_link!(module, type_only [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [[ManagedAgentTeamOptions], [WorkerRuntime]] from "./managed-types.ts");
    ts_link!(module, type_only [[ManagedModelInput]] from "./managed-model-input.ts");
    ts_link!(module, mixed [[modelResults]] from "./team-results.ts");
    ts_link!(module, mixed [[parseModel], [renderResult], [toolFacts]] from "./rust-model-tools-host.ts");
    ts_link!(module, mixed [[teamSurface]] from "./rust-surface.ts");
    struct SurfaceHost;
    impl Declaration for SurfaceHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "SurfaceHost",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "team",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AgentTeam"),
                        docs: &[],
                    },
                    Member {
                        name: "options",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ManagedAgentTeamOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "input",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ManagedModelInput"),
                        docs: &[],
                    },
                    Member {
                        name: "peerSend",
                        optional: true,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "sender",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "target",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "message",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "options",
                                    optional: false,
                                    rest: false,
                                    ty: Type::Object(vec![
                                        Member {
                                            name: "signal",
                                            optional: false,
                                            format: MemberFormat::Mutable,
                                            ty: named("AbortSignal"),
                                            docs: &[],
                                        },
                                        Member {
                                            name: "interrupt",
                                            optional: false,
                                            format: MemberFormat::Mutable,
                                            ty: named("boolean"),
                                            docs: &[],
                                        },
                                    ]),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("unknown")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "worker",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "name",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(Type::Union(vec![named("WorkerRuntime"), named("undefined")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "resume",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "targets",
                                optional: false,
                                rest: false,
                                ty: Type::Array(Box::new(named("string")), true),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<SurfaceHost>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Arrow,
        vec![
            Capability::Binding("markControl"),
            Capability::Binding("defineTool"),
            Capability::Binding("modelResults"),
            Capability::Binding("parseModel"),
            Capability::Binding("renderResult"),
            Capability::Binding("toolFacts"),
            Capability::Binding("teamSurface"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "connectModelSurface",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("host", named("SurfaceHost"))],
                generic: vec![],
                result: Type::Object(vec![
                    Member {
                        name: "port",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("TeamPort"),
                        docs: &[],
                    },
                    Member {
                        name: "legacyPort",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("TeamPort"),
                        docs: &[],
                    },
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamModelSurface"),
                Slot::Packet(&[Slot::Value("host")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
