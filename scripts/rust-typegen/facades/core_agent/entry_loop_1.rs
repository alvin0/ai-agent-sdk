use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn loop_events(module: &mut Module) {
    module.star("./event-types.ts");
}

pub(super) fn loop_index(module: &mut Module) {
    ts_link!(module, mixed_export [[requestRetryHook], [type RequestRetryOptions]] from "./request-retry.ts");
    ts_link!(module, mixed_export [[createTerminalRecoveryMessage]] from "./turn/terminal-answer.ts");
    ts_link!(module, mixed_export [[runTurn], [type RunTurnOptions]] from "./run-turn.ts");
    ts_link!(module, mixed_export [
        [runToolCalls], [type RunToolCallsOptions], [type ToolCallsOutcome]
    ] from "./schedule-host.ts");
    ts_link!(module, type_export [
        [AgentEvent], [AssistantContentTiming], [BeforeStepContext], [CheckpointContext], [CompactionBackoffReason],
       [ExhaustedBudget], [RequestErrorContext], [StepDecision], [StreamedAssistantTextPhase], [StreamedReasoningKind],
       [TurnBounds], [TurnEndContext], [TurnEndDecision], [TurnEndReason], [TurnHooks], [TurnOutcome]
    ] from "./types.ts");
}

pub(super) fn loop_program_support(module: &mut Module) {
    ts_link!(module, mixed_export [
        [validPrograms], [describe], [refuse], [checkpointFailure]
    ] from "./descriptor-host.ts");
}

pub(super) fn loop_program(module: &mut Module) {
    ts_link!(module, type_only [[ToolAdmission]] from "./admission.ts");
    ts_link!(module, type_only [[ToolCallHost]] from "./tool-call-support.ts");
    ts_link!(module, type_only [[ProgramGrant]] from "../tool/nested.ts");
    ts_link!(module, type_only [[ProgramResultStore]] from "../tool/program-results.ts");
    ts_link!(module, mixed_export [[ProgramRun], [MAX_NESTED_ARGUMENT_BYTES]] from "./program-host.ts");
    ts_link!(module, mixed_export [[validPrograms], [describe], [refuse]] from "./program-support.ts");
    struct StepRuntime;
    impl Declaration for StepRuntime {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "StepRuntime",
                docs: &["What every slot of one step shares."],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "admission",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ToolAdmission"),
                        docs: &[],
                    },
                    Member {
                        name: "maxDurationMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "teardownTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxResultBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "programCatalog",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Indexed(
                            Box::new(named("ToolCallHost")),
                            Box::new(crate::render::literal("catalog")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "programs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("ReadonlyMap", vec![named("string"), named("ProgramGrant")]),
                        docs: &[],
                    },
                    Member {
                        name: "programResults",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("ProgramResultStore"), named("undefined")]),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<StepRuntime>();
}

pub(super) fn loop_queue(module: &mut Module) {
    ts_link!(module, mixed_export [[AwaitedEventQueue]] from "./event-host.ts");
}

pub(super) fn loop_run_turn(module: &mut Module) {
    ts_link!(module, mixed [[runTurnHost], [deliverTurnHost]] from "../../internal/rust-host/run-turn-port.ts");
    ts_link!(module, type_only [[AgentEvent]] from "./types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./turn/types.ts");
    emit_forward(
        module,
        Forward {
            name: "runTurn",
            docs: &["Run one bounded turn as a backpressured event stream."],
            signature: Signature {
                params: vec![Parameter::required("options", named("RunTurnOptions"))],
                generic: vec![],
                result: applied("AsyncIterable", vec![named("AgentEvent")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("runTurnHost"),
            construct: false,
            arguments: &[Slot::Value("options")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "deliverTurn",
            docs: &["Deliver events directly to the enclosing agent's backpressured sink."],
            signature: Signature {
                params: vec![
                    Parameter::required("options", named("RunTurnOptions")),
                    Parameter::required(
                        "consume",
                        Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentEvent"),
                            }],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                    ),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("void")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("deliverTurnHost"),
            construct: false,
            arguments: &[Slot::Value("options"), Slot::Value("consume")],
            result: ResultMode::Return,
        },
    );
    ts_link!(module, type_export [[RunTurnOptions]] from "./turn/types.ts");
}

pub(super) fn loop_schedule_output(module: &mut Module) {
    ts_link!(module, mixed_export [[boundOutput]] from "./output-host.ts");
}

pub(super) fn loop_schedule(module: &mut Module) {
    ts_link!(module, mixed_export [[runToolCalls], [scheduleToolCalls]] from "./schedule-host.ts");
    ts_link!(module, type_export [
        [RunToolCallsOptions], [ToolCallsOutcome], [InternalScheduleOptions]
    ] from "./schedule-host.ts");
}

pub(super) fn loop_tool_call_support(module: &mut Module) {
    ts_link!(module, mixed_export [
        [immutableResult], [serializedBytes], [teardownFailure], [emitEvent], [errorCode], [messageOf], [now]
    ] from "./tool-result-host.ts");
    ts_link!(module, type_export [[ToolCallHost]] from "./tool-result-host.ts");
    ts_link!(module, mixed_export [[raceWithSignal], [withApprovalEvents]] from "./tool-call-host.ts");
}

pub(super) fn loop_turn_budget_reminders(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[createUserMessage]] from "../../../message/index.ts");
    ts_link!(module, type_only [[ModelCallReport]] from "../../../observation/index.ts");
    ts_link!(module, mixed [[turnBudgetTokens]] from "./report-budget.ts");
    ts_link!(module, type_only [[ResolvedTurnBounds]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    struct BudgetReminderContext;
    impl Declaration for BudgetReminderContext {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "BudgetReminderContext",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "options",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("RunTurnOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "bounds",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("ResolvedTurnBounds"),
                        docs: &[],
                    },
                    Member {
                        name: "maxTotalTokens",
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
                        name: "modelCallReports",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("ModelCallReport")), false),
                        docs: &[],
                    },
                    Member {
                        name: "tokenRemindersSent",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "stepReminderSent",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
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
                        name: "workSteps",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(vec![], Box::new(named("number"))),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<BudgetReminderContext>();
    emit_forward(
        module,
        Forward {
            name: "remindTurnBudgets",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("BudgetReminderContext"))],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnBudgetReminder"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Record(&["turnBudgetTokens", "createUserMessage"]),
            ],
            result: ResultMode::Return,
        },
    );
}
