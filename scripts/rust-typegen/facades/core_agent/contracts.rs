use super::super::{Binding::Value, Body, Function, Module, Parameter, Signature, Type, applied, link, named};
use crate::contracts::agent;

pub(super) fn accounting(module: &mut Module) {
    link(
        module,
        true,
        &[Value("AGENT_ACCOUNTING_ERROR_CODES"), Value("AgentRunError")],
        "./error.ts",
    );
    link(
        module,
        true,
        &[
            Value("authoritativeTokenUsage"),
            Value("budgetTokenTotal"),
            Value("getUsageTotals"),
            Value("summarizeModelCallUsage"),
        ],
        "./ledger.ts",
    );
    agent::accounting::index::emit(module);
}

pub(super) fn ledger_policy(module: &mut Module) {
    agent::accounting::ledger_policy::emit_imports(module);
    link(module, false, &[Value("ledgerUsage")], "./usage.ts");
    agent::accounting::ledger_policy::emit_types(module);
    Function {
        name: "applyModelCallUsagePolicy",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(
            vec![Parameter::required("input", named("UsagePolicyInput"))],
            Type::Union(vec![
                named("ModelCallPolicyDecision"),
                applied("Promise", vec![named("ModelCallPolicyDecision")]),
            ]),
        ),
        body: Body::DirectOperation {
            entry: "ledgerUsage",
            operation: "apply",
        },
    }
    .emit(module);
}

pub(super) fn turn_types(module: &mut Module) {
    agent::r#loop::turn::types::emit_imports(module);
    link(module, false, &[Value("History")], "../../history/history.ts");
    agent::r#loop::turn::types::emit_types(module);
}

pub(super) fn mode(module: &mut Module) {
    module.line("export {");
    values(module, &["AGENT_CONTROL_TOOLS", "UNCHANGED_ANSWER_MARKER", "runAgent"]);
    agent::mode::index::mode_types(module);
    from(module, "./run-agent-contract.ts");
    module.line("export {");
    values(module, &["createUserInputBroker", "fixedUserInputBroker"]);
    agent::mode::index::broker_types(module);
    from(module, "./user-input.ts");
}

pub(super) fn skill(module: &mut Module) {
    module.line("export {");
    values(
        module,
        &[
            "MAX_SKILL_INSTRUCTIONS_CHARS",
            "MAX_SKILL_ID_CHARS",
            "MAX_SKILL_NAME_CHARS",
            "MAX_SKILL_DESCRIPTION_CHARS",
            "MAX_SKILL_WHEN_TO_USE_CHARS",
            "MAX_SKILL_CANDIDATES",
            "MAX_SKILL_DIAGNOSTIC_ID_CHARS",
            "SKILL_CANDIDATE_DIAGNOSTIC_CODE",
            "SKILL_CANDIDATE_LIMITS",
            "MAX_SKILL_RESOURCE_CHARS",
            "MAX_SKILL_RESOURCE_PATH_CHARS",
            "SKILL_ID_PATTERN",
            "defineSkill",
            "defineSkillProvider",
            "SkillCandidateValidationError",
            "validateCandidate",
            "validateSkillId",
            "validateSkillResourcePath",
            "validateSkillSource",
        ],
    );
    agent::skill::index::definition_types(module);
    from(module, "./definition.ts");
    agent::skill::index::diagnostic_types(module);
    module.line("export {");
    values(module, &["SkillCatalog"]);
    agent::skill::index::catalog_types(module);
    from(module, "./catalog.ts");
    module.line("export {");
    values(
        module,
        &[
            "SKILL_TOOL_NAMES",
            "createSkillTools",
            "renderSkillCatalog",
            "resolveSkillOptions",
        ],
    );
    agent::skill::index::tool_types(module);
    from(module, "./tools.ts");
}

fn values(module: &mut Module, names: &[&str]) {
    for name in names {
        module.line(&format!("  {name},"));
    }
}

fn from(module: &mut Module, path: &str) {
    module.line(&format!("}} from {}", super::super::quote(path)));
}

pub(super) fn tool_pipeline(module: &mut Module) {
    agent::tool::pipeline_contract::emit_imports(module);
    link(module, false, &[Value("toolPipelineBridge")], "./pipeline-bindings.ts");
    link(module, true, &[Value("toolFailure")], "./pipeline-support.ts");
    link(
        module,
        false,
        &[Value("captureDispatch"), Value("dispatchCaptured")],
        "../../internal/rust-host/tool-capture.ts",
    );
    link(
        module,
        false,
        &[Value("prepareToolEffects")],
        "./preparation-effects.ts",
    );
    link(module, false, &[Value("installSingleDispatch")], "./single-dispatch.ts");
    agent::tool::pipeline_contract::emit_types(module);
    module.line("/** Resolve, parse exactly once, validate and classify one call. */");
    module.line("export function prepareToolCall(options: DispatchToolCallOptions): PreparedToolCall {");
    module.line("  return prepareToolEffects(captureDispatch(options))");
    module.line("}");
    for (name, operation, params, result, comments) in [
        (
            "authorizeToolCall",
            "authorize",
            vec![Parameter::required("prepared", named("PreparedToolCall"))],
            applied("Promise", vec![named("AuthorizationOutcome")]),
            &["Ordered pre-policy and approval stage."][..],
        ),
        (
            "dispatchAuthorizedToolCall",
            "body",
            vec![
                Parameter::required("call", named("AuthorizedToolCall")),
                Parameter::optional("waits", named("ProgramWaits")),
            ],
            applied("Promise", vec![named("ToolExecutionResult")]),
            &["Only the body stage overlaps sibling tools."][..],
        ),
        (
            "finalizeToolCall",
            "finalize",
            vec![
                Parameter::required("call", named("AuthorizedToolCall")),
                Parameter::required("executed", named("ToolExecutionResult")),
            ],
            applied("Promise", vec![named("ToolExecutionResult")]),
            &["Ordered post-policy stage."][..],
        ),
        (
            "dispatchToolCall",
            "dispatch",
            vec![Parameter::required("options", named("DispatchToolCallOptions"))],
            applied("Promise", vec![named("ToolExecutionResult")]),
            &["Dispatch a single call through every stage."][..],
        ),
    ] {
        Function {
            name,
            comments,
            overloads: vec![],
            signature: Signature::new(params, result),
            body: Body::DirectOperation {
                entry: if operation == "dispatch" {
                    "dispatchCaptured"
                } else {
                    "toolPipelineBridge"
                },
                operation,
            },
        }
        .emit(module);
    }
    module.line("installSingleDispatch(dispatchToolCall)");
}

pub(super) fn schedule(module: &mut Module) {
    use super::super::DefaultValue;
    use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};

    agent::r#loop::schedule_host::emit_imports(module);
    link(module, false, &[Value("driveToolSchedule")], "./schedule-driver.ts");
    agent::r#loop::schedule_host::emit_options(module);
    let options = || Parameter::required("options", named("RunToolCallsOptions"));
    let result = || applied("Promise", vec![named("ToolCallsOutcome")]);
    emit_forward(
        module,
        Forward {
            name: "runToolCalls",
            docs: &["Execute safe siblings concurrently while committing every result in model order."],
            signature: Signature::new(vec![options()], result()),
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("scheduleToolCalls"),
            arguments: &[Slot::Value("options")],
            result: ResultMode::Return,
            construct: false,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "scheduleToolCalls",
            docs: &["{@link runToolCalls} with the loop's internal options."],
            signature: Signature::new(
                vec![
                    options(),
                    Parameter::defaulted("internal", named("InternalScheduleOptions"), DefaultValue::EmptyObject),
                ],
                result(),
            ),
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("driveToolSchedule"),
            arguments: &[Slot::Value("options"), Slot::Value("internal")],
            result: ResultMode::Return,
            construct: false,
        },
    );
}
