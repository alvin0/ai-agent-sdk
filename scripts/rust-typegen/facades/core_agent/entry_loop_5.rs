use super::super::{Module, Parameter, Signature, Type, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn loop_turn_tool_budget_reminders(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    struct ToolBudgetReminderContext;
    impl Declaration for ToolBudgetReminderContext {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "ToolBudgetReminderContext",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "maxToolCalls",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "toolCalls",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "budgetReminders",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("number")), false),
                        docs: &[],
                    },
                    Member {
                        name: "budgetIsAWall",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "budgetRemindersSent",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "overBudgetNoticesSent",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "appendBudgetNotice",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "text",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<ToolBudgetReminderContext>();
    emit_forward(
        module,
        Forward {
            name: "remindToolBudget",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("ToolBudgetReminderContext"))],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("toolBudgetReminder"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Record(&[]),
            ],
            result: ResultMode::Return,
        },
    );
}

