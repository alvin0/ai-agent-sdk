use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ContentBlock]] from "../../message/index.ts");
    ts_link!(module, type_only [
        [AgentMessageRecord], [AgentMessageDelivery], [SendAgentMessageRequest], [LinkedAgentResult]
    ] from "./types.ts");
    ts_link!(module, type_only [[LocalMemberRuntime], [AddressableMember]] from "./team-runtime-types.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[messageContent], [byteLength], [deepCloneFreeze]] from "./common.ts");
    emit_table(
        module,
        "messageHooks",
        true,
        TableForm::Arrow,
        vec![
            Capability::Binding("agentPolicy"),
            Capability::Binding("messageContent"),
            Capability::Binding("byteLength"),
            Capability::Binding("deepCloneFreeze"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "messageDelivery",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("sender", named("LocalMemberRuntime")),
                    Parameter::required("target", named("AddressableMember")),
                    Parameter::required("request", named("SendAgentMessageRequest")),
                ],
                generic: vec![],
                result: named("AgentMessageDelivery"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamDelivery"),
                Slot::Packet(&[
                    Slot::Label("mode"),
                    Slot::Value("sender"),
                    Slot::Value("target"),
                    Slot::Value("request"),
                ]),
                Slot::Capture("messageHooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "frameTeamMessage",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("id", named("string")),
                    Parameter::required("sender", named("LocalMemberRuntime")),
                    Parameter::required("request", named("SendAgentMessageRequest")),
                    Parameter::required("maxMessageBytes", named("number")),
                ],
                generic: vec![],
                result: Type::Object(vec![
                    Member {
                        name: "framed",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("ContentBlock")), true),
                        docs: &[],
                    },
                    Member {
                        name: "contentBytes",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamDelivery"),
                Slot::Packet(&[
                    Slot::Label("frame"),
                    Slot::Value("id"),
                    Slot::Value("sender"),
                    Slot::Value("request"),
                    Slot::Value("maxMessageBytes"),
                ]),
                Slot::Capture("messageHooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "acceptedMessageRecord",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required(
                        "identity",
                        Type::Object(vec![
                            Member {
                                name: "id",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: named("string"),
                                docs: &[],
                            },
                            Member {
                                name: "teamId",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: named("string"),
                                docs: &[],
                            },
                            Member {
                                name: "sender",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: named("LocalMemberRuntime"),
                                docs: &[],
                            },
                            Member {
                                name: "target",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: named("AddressableMember"),
                                docs: &[],
                            },
                        ]),
                    ),
                    Parameter::required("delivery", named("AgentMessageDelivery")),
                    Parameter::required(
                        "payload",
                        Type::Object(vec![
                            Member {
                                name: "framed",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: Type::Array(Box::new(named("ContentBlock")), true),
                                docs: &[],
                            },
                            Member {
                                name: "result",
                                optional: false,
                                format: MemberFormat::Readonly,
                                ty: Type::Union(vec![named("LinkedAgentResult"), named("undefined")]),
                                docs: &[],
                            },
                        ]),
                    ),
                ],
                generic: vec![],
                result: named("AgentMessageRecord"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamDelivery"),
                Slot::Packet(&[
                    Slot::Label("record"),
                    Slot::Value("identity"),
                    Slot::Value("delivery"),
                    Slot::Value("payload"),
                ]),
                Slot::Capture("messageHooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
