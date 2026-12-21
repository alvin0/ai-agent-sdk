use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn loop_turn_finalize_window(module: &mut Module) {
    ts_link!(module, type_only [[Message]] from "../../../message/index.ts");
    ts_link!(module, type_only [[ExhaustedBudget], [TurnOutcome]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    ts_link!(module, mixed [[hasQueuedInput]] from "./model-request-boundary.ts");
    ts_link!(module, type_only [[ModelCallReport]] from "../../../observation/index.ts");
    ts_link!(module, mixed [[costliestRequest], [turnBudgetTokens]] from "./report-budget.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    struct FinalizableReason;
    impl Declaration for FinalizableReason {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "FinalizableReason",
                docs: &[],
                generic: vec![],
                ty: applied(
                    "Extract",
                    vec![
                        Type::Indexed(
                            Box::new(named("TurnOutcome")),
                            Box::new(crate::render::literal("reason")),
                        ),
                        Type::Union(vec![
                            Type::Object(vec![Member {
                                name: "kind",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: crate::render::literal("budget-exhausted"),
                                docs: &[],
                            }]),
                            Type::Object(vec![Member {
                                name: "kind",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: crate::render::literal("completed"),
                                docs: &[],
                            }]),
                        ]),
                    ],
                ),
            }
        }
    }
    module.item::<FinalizableReason>();
    struct WindowContext;
    impl Declaration for WindowContext {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "WindowContext",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "maxTotalTokens",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "modelCallReports",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("ModelCallReport")), true),
                        docs: &[],
                    },
                    Member {
                        name: "options",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("RunTurnOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "reason",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Indexed(
                                Box::new(named("TurnOutcome")),
                                Box::new(crate::render::literal("reason")),
                            ),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "text",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "finalizeUntil",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "finalizeSteps",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "workStep",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxSteps",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "signal",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("AbortSignal"),
                        docs: &[],
                    },
                    Member {
                        name: "admissionStop",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(
                            vec![],
                            Box::new(Type::Union(vec![
                                Type::Indexed(
                                    Box::new(named("TurnOutcome")),
                                    Box::new(crate::render::literal("reason")),
                                ),
                                named("undefined"),
                            ])),
                        ),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<WindowContext>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("hasQueuedInput"),
            Hook::Value("costliestRequest"),
            Hook::Value("turnBudgetTokens"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "openFinalizeWindow",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("WindowContext"))],
                generic: vec![],
                result: Type::Union(vec![
                    Type::Object(vec![
                        Member {
                            name: "origin",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("FinalizableReason"),
                            docs: &[],
                        },
                        Member {
                            name: "budget",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("ExhaustedBudget"),
                            docs: &[],
                        },
                        Member {
                            name: "message",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: Type::Union(vec![named("Message"), named("undefined")]),
                            docs: &[],
                        },
                        Member {
                            name: "until",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("number"),
                            docs: &[],
                        },
                        Member {
                            name: "promptSeq",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("number"),
                            docs: &[],
                        },
                    ]),
                    named("undefined"),
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("openFinalizeWindow"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

