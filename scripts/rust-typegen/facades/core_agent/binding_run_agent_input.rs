use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[startChildWait]] from "../tool/program-waits.ts");
    ts_link!(module, mixed [[AGENT_CONTROL_TOOLS]] from "./control-tools.ts");
    ts_link!(module, mixed [[agentGlue]] from "./glue.ts");
    ts_link!(module, mixed [[defineTool], [type ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "../loop/run-turn.ts");
    ts_link!(module, type_only [[AgentRunEvent], [AgentMode], [DeepState]] from "./run-agent.ts");
    ts_link!(module, type_only [[UserInputBroker], [UserInputQuestion]] from "./user-input.ts");
    ts_link!(module, mixed [
        [parseUserInput], [requestUserInputSchema], [validateUserResponse]
    ] from "./run-agent-support.ts");
    struct UserInputToolOptions;
    impl Declaration for UserInputToolOptions {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "UserInputToolOptions",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "mode",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied("Exclude", vec![named("AgentMode"), crate::render::literal("basic")]),
                        docs: &[],
                    },
                    Member {
                        name: "broker",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("UserInputBroker"),
                        docs: &[],
                    },
                    Member {
                        name: "state",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("DeepState"),
                        docs: &[],
                    },
                    Member {
                        name: "emit",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentRunEvent"),
                            }],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "waitMs",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &["Opt-in answer deadline."],
                    },
                    Member {
                        name: "accounting",
                        optional: true,
                        format: MemberFormat::Mutable,
                        ty: Type::Indexed(
                            Box::new(named("RunTurnOptions")),
                            Box::new(crate::render::literal("accounting")),
                        ),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<UserInputToolOptions>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Record,
        vec![
            Capability::Property("name", "AGENT_CONTROL_TOOLS", "requestUserInput"),
            Capability::Binding("defineTool"),
            Capability::Binding("startChildWait"),
            Capability::Binding("parseUserInput"),
            Capability::Binding("requestUserInputSchema"),
            Capability::Binding("validateUserResponse"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "userInputTool",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("UserInputToolOptions"))],
                generic: vec![],
                result: applied(
                    "ToolDefinition",
                    vec![Type::Object(vec![Member {
                        name: "questions",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Array(Box::new(named("UserInputQuestion")), true),
                        docs: &[],
                    }])],
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("userInputTool"),
                Slot::Packet(&[Slot::Value("options")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}
