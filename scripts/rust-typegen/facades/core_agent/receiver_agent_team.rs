use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::receiver_shape::{
    ReceiverClass, ReceiverDispatch, ReceiverField, ReceiverMethod, register_prototype_method,
};
use crate::render::Argument;

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[TeamSettlementUsage]] from "./team-observation.ts");
    ts_link!(module, type_only [[TeamSnapshot], [TeamWakeReason]] from "./team-timeline.ts");
    ts_link!(module, type_only [[ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, type_only [[ContentBlock]] from "../../message/index.ts");
    ts_link!(module, type_only [
        [TeamMemberAttachmentOptions], [TeamPort], [TeamSessionPort], [TeamToolAccess]
    ] from "./contracts.ts");
    ts_link!(module, type_only [
        [AgentMemberOutcome], [AgentMessageRecord], [AgentTeamEvent], [AgentTeamMember], [AgentTeamOptions],
        [LinkAgentOptions], [SendAgentMessageRequest], [SendAgentMessageResult]
    ] from "./types.ts");
    ts_link!(module, mixed [[registerMembersMethod], [teamBridge]] from "./team-control-plane-host.ts");
    ReceiverClass {
        name: "AgentTeam",
        comments: &[],
        implements: Some("TeamPort"),
        fields: vec![
            ReceiverField {
                name: "id",
                ty: named("string"),
                private: false,
                readonly: true,
                optional: false,
            },
            ReceiverField {
                name: "ownRemoteTask",
                ty: Type::Callback(
                    vec![Argument {
                        name: "signal",
                        optional: false,
                        rest: false,
                        ty: named("AbortSignal"),
                    }],
                    Box::new(Type::Callback(vec![], Box::new(named("void")))),
                ),
                private: true,
                readonly: true,
                optional: true,
            },
        ],
        constructor: vec![
            Parameter::optional("options", named("AgentTeamOptions")),
            Parameter::optional(
                "ownRemoteTask",
                Type::Union(vec![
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
            ),
        ],
        initializer: "init",
        dispatch: ReceiverDispatch::Direct("teamBridge"),
        methods: vec![
            ReceiverMethod {
                name: "observeInvocation",
                operation: "observeInvocation",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("member", named("string")),
                        Parameter::required("signal", named("AbortSignal")),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "attach",
                operation: "attach",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("session", named("TeamSessionPort")),
                        Parameter::optional("options", named("TeamMemberAttachmentOptions")),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "linkAgent",
                operation: "linkAgent",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("options", named("LinkAgentOptions"))],
                    Type::Callback(vec![], Box::new(named("void"))),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "detach",
                operation: "detach",
                comments: &[],
                signature: Signature::new(vec![Parameter::required("name", named("string"))], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "snapshot",
                operation: "snapshot",
                comments: &["Detached metadata summary; no prompt, message or worker result content."],
                signature: Signature::new(vec![], named("TeamSnapshot")),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "members",
                operation: "members",
                comments: &[],
                signature: Signature::new(vec![], Type::Array(Box::new(named("AgentTeamMember")), true)),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "subscribe",
                operation: "subscribe",
                comments: &["Subscribe to runtime lifecycle events without replacing host hooks."],
                signature: Signature::new(
                    vec![Parameter::required(
                        "listener",
                        Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentTeamEvent"),
                            }],
                            Box::new(named("void")),
                        ),
                    )],
                    Type::Callback(vec![], Box::new(named("void"))),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "messages",
                operation: "messages",
                comments: &[],
                signature: Signature::new(vec![], Type::Array(Box::new(named("AgentMessageRecord")), true)),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "sendMessage",
                operation: "sendMessage",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("request", named("SendAgentMessageRequest"))],
                    applied("Promise", vec![named("SendAgentMessageResult")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "followup",
                operation: "followup",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("from", named("string")),
                        Parameter::required("target", named("string")),
                        Parameter::required(
                            "message",
                            Type::Union(vec![
                                named("string"),
                                Type::Array(Box::new(named("ContentBlock")), true),
                            ]),
                        ),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("SendAgentMessageResult")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "whenIdle",
                operation: "whenIdle",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "notifySteer",
                operation: "notifySteer",
                comments: &[],
                signature: Signature::new(vec![Parameter::required("name", named("string"))], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "wake",
                operation: "wake",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::optional("reason", named("TeamWakeReason")),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "cancel",
                operation: "cancel",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::optional("reason", named("unknown")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "dispose",
                operation: "dispose",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::optional("reason", named("unknown"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "toolsFor",
                operation: "toolsFor",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::optional("access", named("TeamToolAccess")),
                        Parameter::optional(
                            "whenIdle",
                            Type::Callback(
                                vec![
                                    Argument {
                                        name: "target",
                                        optional: false,
                                        rest: false,
                                        ty: named("string"),
                                    },
                                    Argument {
                                        name: "signal",
                                        optional: true,
                                        rest: false,
                                        ty: named("AbortSignal"),
                                    },
                                ],
                                Box::new(applied("Promise", vec![named("void")])),
                            ),
                        ),
                    ],
                    Type::Array(Box::new(applied("ToolDefinition", vec![named("any")])), true),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "instructionsFor",
                operation: "instructionsFor",
                comments: &[],
                signature: Signature::new(vec![Parameter::required("name", named("string"))], named("string")),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "messageByteLimit",
                operation: "messageByteLimit",
                comments: &[],
                signature: Signature::new(vec![], named("number")),
                getter: true,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "beginWait",
                operation: "beginWait",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("sender", named("string")),
                        Parameter::required("targets", Type::Array(Box::new(named("string")), true)),
                    ],
                    Type::Callback(vec![], Box::new(named("void"))),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "recordOutcome",
                operation: "recordOutcome",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::required("outcome", named("AgentMemberOutcome")),
                        Parameter::optional("report", named("TeamSettlementUsage")),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "markPending",
                operation: "markPending",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::required(
                            "until",
                            Type::Union(vec![applied("Promise", vec![named("void")]), named("undefined")]),
                        ),
                    ],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
        ],
    }
    .emit(module);
    register_prototype_method(module, "registerMembersMethod", "AgentTeam", "members");
}
