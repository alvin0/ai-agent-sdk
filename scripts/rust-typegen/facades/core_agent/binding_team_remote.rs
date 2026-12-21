use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[AgentTeamEvent], [LinkedAgentResult]] from "./types.ts");
    ts_link!(module, type_only [[RemoteMemberRuntime]] from "./team-runtime-types.ts");
    ts_link!(module, mixed [[AgentSdkError]] from "../../errors/index.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[createRustHost]] from "../../internal/rust-host/host.ts");
    ts_link!(module, mixed [[runRustTask]] from "../../internal/rust-host/executor.ts");
    ts_link!(module, mixed [[requireTeamRuntime]] from "./team-runtime.ts");
    ts_link!(module, mixed [[byteLength], [errorMessage]] from "./common.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct RemoteDispatchHost;
    impl Declaration for RemoteDispatchHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "RemoteDispatchHost",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "maxMessages",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxLinkedResultBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "operationTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "lifecycle",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AbortSignal"),
                        docs: &[],
                    },
                    Member {
                        name: "ownRemoteTask",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![
                            Type::Callback(
                                vec![Argument {
                                    name: "signal",
                                    optional: false,
                                    rest: false,
                                    ty: named("AbortSignal"),
                                }],
                                Box::new(Type::Callback(vec![], Box::new(named("void")))),
                            ),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "emit",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentTeamEvent"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<RemoteDispatchHost>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Arrow,
        vec![
            Capability::Binding("AgentSdkError"),
            Capability::Binding("agentPolicy"),
            Capability::Binding("createRustHost"),
            Capability::Binding("runRustTask"),
            Capability::Binding("requireTeamRuntime"),
            Capability::Binding("byteLength"),
            Capability::Binding("errorMessage"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "dispatchRemote",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("member", named("RemoteMemberRuntime")),
                    Parameter::required(
                        "input",
                        Type::Indexed(
                            Box::new(applied(
                                "Parameters",
                                vec![Type::Indexed(
                                    Box::new(Type::Indexed(
                                        Box::new(named("RemoteMemberRuntime")),
                                        Box::new(crate::render::literal("transport")),
                                    )),
                                    Box::new(crate::render::literal("send")),
                                )],
                            )),
                            Box::new(named("0")),
                        ),
                    ),
                    Parameter::required("host", named("RemoteDispatchHost")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("LinkedAgentResult")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamRemote"),
                Slot::Packet(&[Slot::Value("member"), Slot::Value("input"), Slot::Value("host")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
