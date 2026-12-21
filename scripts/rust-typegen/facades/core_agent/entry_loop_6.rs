use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn loop_turn_work_step(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[requestModelRound]] from "./request-round.ts");
    ts_link!(module, mixed [[accountingUsageStop]] from "./usage-stop.ts");
    ts_link!(module, mixed [[remindTurnBudgets]] from "./budget-reminders.ts");
    ts_link!(module, mixed [[prepareDispatch]] from "./dispatch-preparation.ts");
    ts_link!(module, mixed [[recordToolResults]] from "./tool-progress.ts");
    ts_link!(module, mixed [[remindToolBudget]] from "./tool-budget-reminders.ts");
    ts_link!(module, mixed [[processModelRound]] from "./round-decision.ts");
    ts_link!(module, mixed [[warnToolCycle]] from "./tool-warnings.ts");
    ts_link!(module, mixed [[assessExhaustion]] from "./exhaustion.ts");
    ts_link!(module, mixed [[dispatchRoundTools]] from "./dispatch-scheduler.ts");
    ts_link!(module, mixed [[roundUsageStop], [roundPhase]] from "./round-commit.ts");
    ts_link!(module, mixed [[forceAnswer]] from "./final-round.ts");
    ts_link!(module, mixed [[runOptionalHook]] from "./hooks.ts");
    ts_link!(module, type_only [[TurnState]] from "./state.ts");
    ts_link!(module, type_only [[RoundResult]] from "./types.ts");
    struct WorkRound;
    impl Declaration for WorkRound {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "WorkRound",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "step",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "round",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("RoundResult"),
                        docs: &[],
                    },
                    Member {
                        name: "decision",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied(
                            "Awaited",
                            vec![applied("ReturnType", vec![Type::Query("processModelRound")])],
                        ),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<WorkRound>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("requestModelRound"),
            Hook::Value("accountingUsageStop"),
            Hook::Value("remindTurnBudgets"),
            Hook::Value("prepareDispatch"),
            Hook::Value("recordToolResults"),
            Hook::Value("remindToolBudget"),
            Hook::Value("processModelRound"),
            Hook::Value("warnToolCycle"),
            Hook::Value("assessExhaustion"),
            Hook::Value("dispatchRoundTools"),
            Hook::Value("roundUsageStop"),
            Hook::Value("roundPhase"),
            Hook::Value("forceAnswer"),
            Hook::Value("runOptionalHook"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "prepareWorkRound",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("state", named("TurnState"))],
                generic: vec![],
                result: applied("Promise", vec![named("boolean")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("workStep"),
                Slot::Packet(&[Slot::Label("prepare"), Slot::Value("state")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "requestRound",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("state", named("TurnState"))],
                generic: vec![],
                result: applied("Promise", vec![named("WorkRound")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("workStep"),
                Slot::Packet(&[Slot::Label("request"), Slot::Value("state")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "dispatchWorkRound",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("state", named("TurnState")),
                    Parameter::required("round", named("RoundResult")),
                    Parameter::required("step", named("number")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("boolean")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("workStep"),
                Slot::Packet(&[
                    Slot::Label("dispatch"),
                    Slot::Value("state"),
                    Slot::Value("round"),
                    Slot::Value("step"),
                ]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "canStartWorkRound",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("state", named("TurnState"))],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("workStep"),
                Slot::Packet(&[Slot::Label("canStart"), Slot::Value("state")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}
