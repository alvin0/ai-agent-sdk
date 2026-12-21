use super::super::{Module, Parameter, Type, applied, field, named};
use super::capability_tables::TableForm;
use super::entry_loop_7::{forward, hooks, promise};
use super::shapes::Slot;
use crate::render::{Declaration, Item, literal};

fn readonly_array(name: &'static str) -> Type {
    Type::Array(Box::new(named(name)), true)
}

struct ToolProgress;
impl Declaration for ToolProgress {
    fn declaration() -> Item {
        let repeat = Type::Object(vec![
            field("key", named("string"), false, false, &[]),
            field("count", named("number"), false, false, &[]),
            field("callId", named("string"), false, false, &[]),
            field("succeeded", named("boolean"), false, false, &[]),
        ]);
        let success = applied(
            "Extract",
            vec![
                named("ToolExecutionResult"),
                Type::Object(vec![field("isError", Type::Literal("false".into()), true, false, &[])]),
            ],
        );
        let row = Type::Object(vec![
            field("callId", named("string"), true, false, &[]),
            field("rawArguments", named("string"), true, false, &[]),
            field(
                "definition",
                Type::Union(vec![named("ToolDefinition"), named("undefined")]),
                true,
                false,
                &[],
            ),
            field("result", success, true, false, &[]),
        ]);
        Item::Alias {
            exported: true,
            name: "ToolProgress",
            docs: &[],
            generic: vec![],
            ty: Type::Object(vec![
                field("options", named("RunTurnOptions"), false, false, &[]),
                field("bounds", named("ResolvedTurnBounds"), false, false, &[]),
                field("consecutiveErrors", named("number"), false, false, &[]),
                field("repeatedLimit", named("boolean"), false, false, &[]),
                field("lastRepeat", Type::Union(vec![repeat, named("undefined")]), false, false, &[]),
                field(
                    "successfulCalls",
                    applied("Map", vec![named("string"), row]),
                    false,
                    false,
                    &[],
                ),
            ]),
        }
    }
}

pub(super) fn loop_turn_tool_progress(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[createUserMessage]] from "../../../message/index.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../../internal/rust-host/agent-policy.ts");
    ts_link!(module, type_only [[ToolDefinition], [ToolExecutionResult]] from "../../tool/definition.ts");
    ts_link!(module, type_only [[ResolvedTurnBounds]] from "../types.ts");
    ts_link!(module, type_only [[RoundResult], [RunTurnOptions]] from "./types.ts");
    module.item::<ToolProgress>();
    hooks(module, TableForm::Record, &["createUserMessage", "agentPolicy"]);
    let calls = Type::Indexed(Box::new(named("RoundResult")), Box::new(literal("calls")));
    forward(
        module,
        ("recordToolResults", &[]),
        (
            vec![
                Parameter::required("ctx", named("ToolProgress")),
                Parameter::required("calls", calls),
                Parameter::required("results", readonly_array("ToolExecutionResult")),
                Parameter::required("keys", readonly_array("string")),
            ],
            named("void"),
        ),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[
                Slot::Label("toolProgress"),
                Slot::Value("ctx"),
                Slot::Value("calls"),
                Slot::Value("results"),
                Slot::Value("keys"),
            ]),
            Slot::Value("hooks"),
        ],
    );
}

const CONTEXT_KEYS: [&str; 12] = [
    "modelCallReports",
    "bounds",
    "maxTotalTokens",
    "maxSteps",
    "signal",
    "consecutiveErrors",
    "recoveredReplanKeys",
    "finalizeUntil",
    "maxTurnDurationMs",
    "workSteps",
    "timeSpent",
    "admissionStop",
];

/// `ReturnType<typeof prepareDispatch>`.
fn dispatch_plan() -> Type {
    applied("ReturnType", vec![Type::Query("prepareDispatch")])
}

struct Context;
impl Declaration for Context {
    fn declaration() -> Item {
        let keys = Type::Union(CONTEXT_KEYS.iter().map(|key| literal(key)).collect());
        Item::Alias {
            exported: false,
            name: "Context",
            docs: &[],
            generic: vec![],
            ty: Type::Intersection(vec![
                applied("Pick", vec![named("TurnState"), keys]),
                dispatch_plan(),
                Type::Object(vec![
                    field("round", named("RoundResult"), false, false, &[]),
                    field("scheduled", named("ToolCallsOutcome"), false, false, &[]),
                    field("repeatedLimit", named("boolean"), false, false, &[]),
                ]),
            ]),
        }
    }
}

pub(super) fn loop_turn_exhaustion(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, type_only [[ExhaustedBudget]] from "../types.ts");
    ts_link!(module, type_only [[RoundResult]] from "./types.ts");
    ts_link!(module, type_only [[ToolCallsOutcome]] from "../schedule-host.ts");
    ts_link!(module, mixed [[repeatKey]] from "./repetition.ts");
    ts_link!(module, type_only [[TurnState]] from "./state.ts");
    ts_link!(module, type_only [[prepareDispatch]] from "./dispatch-preparation.ts");
    ts_link!(module, mixed [[reportReserve]] from "./report-budget.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../../internal/rust-host/agent-policy.ts");
    module.item::<Context>();
    hooks(module, TableForm::Record, &["agentPolicy", "reportReserve", "repeatKey"]);
    let result = Type::Object(vec![
        field(
            "exhausted",
            Type::Union(vec![named("ExhaustedBudget"), named("undefined")]),
            false,
            false,
            &[],
        ),
        field("reportReserveReached", named("boolean"), false, false, &[]),
    ]);
    forward(
        module,
        ("assessExhaustion", &[]),
        (vec![Parameter::required("c", named("Context"))], result),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[Slot::Label("exhaustion"), Slot::Value("c")]),
            Slot::Value("hooks"),
        ],
    );
}

pub(super) fn loop_turn_dispatch_scheduler(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, type_only [[TurnState]] from "./state.ts");
    ts_link!(module, type_only [[RoundResult]] from "./types.ts");
    ts_link!(module, mixed [[scheduleToolCalls], [type ToolCallsOutcome]] from "../schedule-host.ts");
    ts_link!(module, mixed [[runHook]] from "./hooks.ts");
    ts_link!(module, type_only [[prepareDispatch]] from "./dispatch-preparation.ts");
    // A factory: `runHook` may still be initializing in an import cycle.
    hooks(module, TableForm::Factory, &["scheduleToolCalls", "runHook"]);
    forward(
        module,
        ("dispatchRoundTools", &[]),
        (
            vec![
                Parameter::required("state", named("TurnState")),
                Parameter::required("plan", dispatch_plan()),
                Parameter::required("round", named("RoundResult")),
                Parameter::required("step", named("number")),
            ],
            promise(named("ToolCallsOutcome")),
        ),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[
                Slot::Label("dispatchTools"),
                Slot::Value("state"),
                Slot::Value("plan"),
                Slot::Value("round"),
                Slot::Value("step"),
            ]),
            Slot::Capture("hooks", &[]),
        ],
    );
}
