use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::receiver_shape::ReceiverMethod;
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, type_only [[CollaborationTaskBoard]] from "./collaboration-board.ts");
    ts_link!(module, type_only [[AgentResponse]] from "../define/session.ts");
    ts_link!(module, type_only [
        [TeamMemberAttachmentOptions], [TeamPort], [TeamSessionPort], [TeamToolAccess]
    ] from "./contracts.ts");
    ts_link!(module, type_only [[ManagedTeamCollaborationOptions]] from "../../contract/collaboration-types.ts");
    ts_link!(module, type_only [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [[SendAgentMessageResult]] from "./types.ts");
    struct CollaborationHost;
    impl Declaration for CollaborationHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "CollaborationHost",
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
                        name: "lead",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "signal",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AbortSignal"),
                        docs: &[],
                    },
                    Member {
                        name: "workerTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "leadHookTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "basePort",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("TeamPort"),
                        docs: &[],
                    },
                    Member {
                        name: "redirect",
                        optional: false,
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
                            ],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "joinMembers",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "signal",
                                optional: true,
                                rest: false,
                                ty: named("AbortSignal"),
                            }],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "initialWork",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![],
                            Box::new(Type::Array(Box::new(applied("Promise", vec![named("void")])), true)),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "cancelMembers",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "reason",
                                    optional: false,
                                    rest: false,
                                    ty: named("unknown"),
                                },
                                Argument {
                                    name: "activeOnly",
                                    optional: true,
                                    rest: false,
                                    ty: named("boolean"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "injectLead",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "message",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<CollaborationHost>();
    // The public team still names this class. The resident engine supplies the live object.
    module.line("export declare class ManagedTeamCollaboration implements TeamPort {");
    module.line("  readonly board: CollaborationTaskBoard");
    module.line("  constructor(options: ManagedTeamCollaborationOptions, host: CollaborationHost)");
    module.line("  private invoke<T>(operation: string, ...args: readonly unknown[]): T");
    declarations(
        module,
        &[
            ReceiverMethod::same_name(
                "observeInvocation",
                Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::required("signal", named("AbortSignal")),
                    ],
                    named("void"),
                ),
            ),
            ReceiverMethod::same_name(
                "attach",
                Signature::new(
                    vec![
                        Parameter::required("session", named("TeamSessionPort")),
                        Parameter::optional("options", named("TeamMemberAttachmentOptions")),
                    ],
                    named("void"),
                ),
            ),
            ReceiverMethod::same_name(
                "instructionsFor",
                Signature::new(vec![Parameter::required("name", named("string"))], named("string")),
            ),
            ReceiverMethod::same_name(
                "toolsFor",
                Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::optional("access", named("TeamToolAccess")),
                    ],
                    Type::Array(Box::new(applied("ToolDefinition", vec![named("any")])), true),
                ),
            ),
            ReceiverMethod::same_name(
                "closeMember",
                Signature::new(vec![Parameter::required("name", named("string"))], named("void")),
            ),
            ReceiverMethod::same_name(
                "send",
                Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::required("target", named("string")),
                        Parameter::required("message", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("SendAgentMessageResult")]),
                ),
            ),
            ReceiverMethod::same_name(
                "sendInput",
                Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::required("target", named("string")),
                        Parameter::required("message", named("string")),
                        Parameter::required(
                            "options",
                            Type::Object(vec![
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
                        ),
                    ],
                    applied(
                        "Promise",
                        vec![Type::Union(vec![
                            named("SendAgentMessageResult"),
                            Type::Object(vec![
                                Member {
                                    name: "target",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("string"),
                                    docs: &[],
                                },
                                Member {
                                    name: "accepted",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("boolean"),
                                    docs: &[],
                                },
                            ]),
                        ])],
                    ),
                ),
            ),
            ReceiverMethod::same_name(
                "whenMembersIdle",
                Signature::new(
                    vec![Parameter::optional("signal", named("AbortSignal"))],
                    applied("Promise", vec![named("void")]),
                ),
            ),
            ReceiverMethod::same_name(
                "whenQuiet",
                Signature::new(
                    vec![Parameter::optional("signal", named("AbortSignal"))],
                    applied("Promise", vec![named("void")]),
                ),
            ),
            ReceiverMethod::same_name(
                "onLeadEnd",
                Signature::new(
                    vec![
                        Parameter::required("canContinue", named("boolean")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
            ),
            ReceiverMethod::same_name(
                "runLead",
                Signature::new(
                    vec![
                        Parameter::required(
                            "run",
                            Type::Callback(vec![], Box::new(applied("Promise", vec![named("AgentResponse")]))),
                        ),
                        Parameter::required("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("AgentResponse")]),
                ),
            ),
        ],
    );
    module.line("}");
}

fn declarations(module: &mut Module, methods: &[ReceiverMethod]) {
    for method in methods {
        let signature = method.signature.render(module);
        module.line(&format!("  {}{signature}", method.name));
    }
}
