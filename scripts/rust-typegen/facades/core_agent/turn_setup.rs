use crate::contracts::agent::r#loop::turn::{model_round_request, state};
use crate::render::Argument;

use super::super::{Body, Function, Module, Parameter, Signature, Type, applied, hooks, named};

pub(super) fn emit_state(module: &mut Module) {
    state::emit_message(module);
    ts_link!(module, mixed [[budgetTokenTotal], [summarizeModelCallUsage]] from "../../accounting/ledger.ts");
    state::emit_context(module);
    ts_link!(module, mixed [[imageRetentionForRun]] from "../../history/image-retention.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[captureProgramGrants], [programSectionId]] from "../../tool/nested.ts");
    ts_link!(module, mixed [[modelToolCatalog], [validateNativeGrants]] from "../../tool/program-exposure.ts");
    ts_link!(module, mixed [[ProgramResultStore]] from "../../tool/program-results.ts");
    ts_link!(module, mixed [[createSpanId], [createTraceId]] from "../../trace/trace.ts");
    state::emit_events(module);
    ts_link!(module, mixed [[now]] from "./common.ts");
    ts_link!(module, mixed [[resolveBounds]] from "./config.ts");
    ts_link!(module, mixed [[maintenanceEmitter]] from "./content.ts");
    ts_link!(module, mixed [[createBudgetNoticeAppender], [createTurnContextSections]] from "./context.ts");
    ts_link!(module, mixed [[turnProgramSections]] from "./program-sections.ts");
    ts_link!(module, mixed [[turnBudgetTokens]] from "./report-budget.ts");
    state::emit_turn_options(module);
    ts_link!(module, mixed [[accountingUsageStop]] from "./usage-stop.ts");
    ts_link!(module, mixed [[createTurnClock]] from "./work-clock.ts");
    state::emit_types(module);

    hooks(
        module,
        "hooks",
        &[
            "budgetTokenTotal",
            "summarizeModelCallUsage",
            "imageRetentionForRun",
            "captureProgramGrants",
            "programSectionId",
            "modelToolCatalog",
            "validateNativeGrants",
            "ProgramResultStore",
            "createSpanId",
            "createTraceId",
            "now",
            "resolveBounds",
            "maintenanceEmitter",
            "createBudgetNoticeAppender",
            "createTurnContextSections",
            "turnProgramSections",
            "turnBudgetTokens",
            "accountingUsageStop",
            "createTurnClock",
        ],
    );
    Function {
        name: "createTurnState",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(
            vec![
                Parameter::required("options", named("RunTurnOptions")),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required(
                    "emit",
                    callback("event", "AgentEvent", applied("Promise", vec![named("void")])),
                ),
            ],
            named("TurnState"),
        ),
        body: Body::Glue {
            entry: "agentGlue",
            operation: "turnState",
            hooks: "hooks",
        },
    }
    .emit(module);
}

pub(super) fn emit_request(module: &mut Module) {
    model_round_request::emit_imports(module);
    ts_link!(module, mixed [[roundRequestBridge]] from "./model-round-request-bindings.ts");
    model_round_request::emit_types(module);

    let context = || Parameter::required("context", named("ModelRoundContext"));
    let metrics = || Parameter::optional("imageRetention", named("ImageRetentionMetrics"));
    for (name, operation, params, result) in [
        (
            "requestSummary",
            "summary",
            vec![Parameter::required("request", named("GenerateOptions")), metrics()],
            applied("Record", vec![named("string"), named("unknown")]),
        ),
        (
            "createRoundContext",
            "context",
            vec![Parameter::required("input", named("ModelRoundInput"))],
            named("ModelRoundContext"),
        ),
        (
            "requestEffects",
            "effects",
            vec![
                context(),
                Parameter::required("record", callback("result", "RoundResult", named("void"))),
            ],
            named("RequestEffects"),
        ),
        (
            "projectDecision",
            "project",
            vec![
                context(),
                Parameter::required("decision", Type::Union(vec![named("StepDecision"), named("undefined")])),
            ],
            Type::Array(Box::new(named("Message")), true),
        ),
        (
            "emitRoundStart",
            "emit",
            vec![
                context(),
                Parameter::required("requestBase", named("GenerateOptions")),
                metrics(),
            ],
            applied("Promise", vec![named("void")]),
        ),
    ] {
        Function {
            name,
            comments: &[],
            overloads: vec![],
            signature: Signature::new(params, result),
            body: Body::DirectOperation {
                entry: "roundRequestBridge",
                operation,
            },
        }
        .emit(module);
    }
}

fn callback(argument: &'static str, ty: &'static str, result: Type) -> Type {
    Type::Callback(
        vec![Argument {
            name: argument,
            ty: named(ty),
            optional: false,
            rest: false,
        }],
        Box::new(result),
    )
}
