use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::receiver_shape::{HookSource, PacketParameter, ReceiverClass, ReceiverDispatch, ReceiverMethod};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [
        [LocalMemberRuntime], [RemoteMemberRuntime], [AddressableMember]
    ] from "./team-runtime-types.ts");
    ts_link!(module, type_only [[AgentTeamEvent]] from "./types.ts");
    ts_link!(module, type_only [[AgentRunEvent]] from "../mode/run-agent.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[withTimeout]] from "./common.ts");
    ts_link!(module, mixed [[localMemberIdle]] from "./team-support.ts");
    ts_link!(module, mixed [[runWakeLoop]] from "./team-wake.ts");
    ts_link!(module, mixed [[AgentSdkError]] from "../../errors/index.ts");
    struct TeamWorkOptions;
    impl Declaration for TeamWorkOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "TeamWorkOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "id",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "disposeTimeoutMs",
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
                        name: "localMembers",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(vec![], Box::new(applied("Iterable", vec![named("LocalMemberRuntime")]))),
                        docs: &[],
                    },
                    Member {
                        name: "remoteMembers",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![],
                            Box::new(applied("Iterable", vec![named("RemoteMemberRuntime")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "cancelMember",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "name",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "reason",
                                    optional: false,
                                    rest: false,
                                    ty: named("unknown"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "clear",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(vec![], Box::new(named("void"))),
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
                    Member {
                        name: "observeAgentEvent",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "member",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "event",
                                    optional: false,
                                    rest: false,
                                    ty: named("AgentRunEvent"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<TeamWorkOptions>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("agentPolicy"),
            Hook::Value("withTimeout"),
            Hook::Value("localMemberIdle"),
            Hook::Value("runWakeLoop"),
            Hook::Value("AgentSdkError"),
        ],
    );
    ReceiverClass {
        name: "TeamWork",
        comments: &[],
        implements: None,
        fields: vec![],
        constructor: vec![Parameter::required("options", named("TeamWorkOptions"))],
        initializer: "init",
        dispatch: ReceiverDispatch::Packet {
            entry: "agentGlue",
            family: "teamWork",
            hooks: HookSource::Table("hooks"),
            operation_param: "op",
            parameter: PacketParameter::Rest { readonly: false },
        },
        methods: vec![
            ReceiverMethod {
                name: "signal",
                operation: "signal",
                comments: &[],
                signature: Signature::new(vec![], named("AbortSignal")),
                getter: true,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "trackSettlement",
                operation: "trackSettlement",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("member", named("LocalMemberRuntime")),
                        Parameter::required("completion", applied("Promise", vec![named("void")])),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "whenIdle",
                operation: "whenIdle",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("member", named("AddressableMember")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "cancel",
                operation: "cancel",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("member", named("AddressableMember")),
                        Parameter::required("reason", named("unknown")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "scheduleWake",
                operation: "scheduleWake",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("member", named("LocalMemberRuntime")),
                        Parameter::required("seq", named("number")),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "dispose",
                operation: "dispose",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("reason", named("unknown"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "assertActive",
                operation: "assertActive",
                comments: &[],
                signature: Signature::new(vec![], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
        ],
    }
    .emit(module);
}
