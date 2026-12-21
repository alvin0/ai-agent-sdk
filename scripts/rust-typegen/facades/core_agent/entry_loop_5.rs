use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn loop_turn_round_decision(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, type_only [[TurnOutcome]] from "../types.ts");
    ts_link!(module, type_only [[RoundResult]] from "./types.ts");
    ts_link!(module, mixed [[commitModelRound]] from "./round-commit.ts");
    ts_link!(module, mixed [[retryErroredRound]] from "./request-retry.ts");
    ts_link!(module, mixed [[finalizeStructuredOutput], [type FinalRoundContext]] from "./final-round.ts");
    ts_link!(module, mixed [[accountingUsageStop]] from "./usage-stop.ts");
    ts_link!(module, mixed [[warnDuplicateToolIds]] from "./tool-warnings.ts");
    ts_link!(module, mixed [[agentTask]] from "../../../internal/rust-host/agent-task.ts");
    struct Reason;
    impl Declaration for Reason {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Reason",
                docs: &[],
                generic: vec![],
                ty: Type::Union(vec![
                    Type::Indexed(
                        Box::new(named("TurnOutcome")),
                        Box::new(crate::render::literal("reason")),
                    ),
                    named("undefined"),
                ]),
            }
        }
    }
    module.item::<Reason>();
    struct Decision;
    impl Declaration for Decision {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Decision",
                docs: &[],
                generic: vec![],
                ty: Type::Union(vec![
                    Type::Object(vec![Member {
                        name: "kind",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            crate::render::literal("dispatch"),
                            crate::render::literal("retry"),
                        ]),
                        docs: &[],
                    }]),
                    Type::Object(vec![
                        Member {
                            name: "kind",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: crate::render::literal("stop"),
                            docs: &[],
                        },
                        Member {
                            name: "reason",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("Reason"),
                            docs: &[],
                        },
                    ]),
                ]),
            }
        }
    }
    module.item::<Decision>();
    struct Context;
    impl Declaration for Context {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Context",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "finalContext",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("FinalRoundContext"),
                        docs: &[],
                    },
                    Member {
                        name: "workSteps",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(vec![], Box::new(named("number"))),
                        docs: &[],
                    },
                    Member {
                        name: "limit",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "usageStop",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("Reason"),
                        docs: &[],
                    },
                    Member {
                        name: "dedicatedFinalOutput",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<Context>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("agentTask"),
            Hook::Value("commitModelRound"),
            Hook::Value("retryErroredRound"),
            Hook::Value("finalizeStructuredOutput"),
            Hook::Value("accountingUsageStop"),
            Hook::Value("warnDuplicateToolIds"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "processModelRound",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("ctx", named("Context")),
                    Parameter::required("round", named("RoundResult")),
                    Parameter::required("step", named("number")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("Decision")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("workRoundDecision"),
                Slot::Packet(&[Slot::Value("ctx"), Slot::Value("round"), Slot::Value("step")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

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

