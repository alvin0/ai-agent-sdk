//! Capabilities admitted by each run entry. Sharing hook and guard fields
//! prevents the session and direct-turn surfaces from silently diverging.
use super::{Module, quote};
const OPTIONS: &[(&str, bool, &[&str])] = &[
    (
        "runtimeLimits",
        true,
        &[
            "maxSteps",
            "maxToolCalls",
            "observerTimeoutMs",
            "toolTeardownTimeoutMs",
            "maxTurnDurationMs",
            "hookTimeoutMs",
            "hookTeardownTimeoutMs",
            "maxParallelToolCalls",
            "onExhausted",
            "maxToolResultBytes",
            "memoryOperationTimeoutMs",
            "maxTotalTokens",
            "maxToolDurationMs",
            "finalizeSteps",
            "maxToolResultTokens",
            "toolResultOverflow",
            "maxModelRequestBytes",
            "maxModelResponseBytes",
            "maxModelStreamEvents",
            "modelTimeoutMs",
            "modelIdleTimeoutMs",
            "teardownTimeoutMs",
            "userInputTimeoutMs",
        ],
    ),
    (
        "invocationEffects",
        false,
        &[
            "signal",
            "model",
            "maxTokens",
            "onEvent",
            "outputFormat",
            "imagePolicy",
            "documentPolicy",
            "validateOutput",
        ],
    ),
    (
        "admissionEvents",
        false,
        &[
            "TaskCreated",
            "TaskCompleted",
            "SubagentStart",
            "SubagentStop",
            "StopFailure",
            "Notification",
            "PreCompact",
            "PostCompact",
            "PostToolUse",
            "PostToolUseFailure",
            "PostToolBatch",
            "PreToolUse",
            "PermissionRequest",
            "PermissionDenied",
            "SessionStart",
            "SessionEnd",
            "Stop",
            "InstructionsLoaded",
            "UserPromptSubmit",
            "PreModelSwitch",
            "PostModelSwitch",
        ],
    ),
];
pub(super) fn keys(m: &mut Module) {
    m.import("import", &["guardOptionNames"], "./run-guard-limits.ts");
    m.line(&format!(
        "export const turnHooks: ReadonlySet<string> = new Set([{}])",
        super::catalog::hook_names().join(", ")
    ));
    for (name, guards, fields) in OPTIONS {
        let extra = if *guards { "...guardOptionNames, " } else { "" };
        let names = fields.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", ");
        m.line(&format!(
            "export const {name}: ReadonlySet<string> = new Set([{extra}{names}])"
        ));
    }
}

/// Option names only. The engine owns defaults, "auto" and the comparisons.
const GUARDS: [&str; 7] = [
    "consecutiveToolErrorWarningAt",
    "repeatToolWarningAt",
    "toolCycleWarningAt",
    "maxToolCycleLength",
    "maxConsecutiveToolErrors",
    "repeatToolLimit",
    "toolCycleLimit",
];

pub(super) fn guards(m: &mut Module) {
    super::codes::emit(m);
    let names = GUARDS.map(quote).join(", ");
    m.line(&format!("export const guardOptionNames = [{names}] as const"));
}

enum Fact {
    Required,
    Present,
    TrueOnly,
    Optional,
    Position,
    Classifier,
}

pub(super) fn registrations(m: &mut Module) {
    use Fact::*;
    let tools = [
        ("name", Required),
        ("classifyConcurrency", Classifier),
        ("budgetExempt", TrueOnly),
        ("completionExempt", TrueOnly),
        ("timeoutMs", Optional),
        ("awaitsPerson", TrueOnly),
        ("maxOutputTokens", Optional),
    ];
    let policies = [
        ("id", Position),
        ("around", Present),
        ("before", Present),
        ("after", Present),
        ("permission", Present),
        ("denied", Present),
    ];
    for (name, ty, path, optional, fields) in [
        (
            "toolRegistrations",
            "ToolDefinition",
            "../../agent/tool/definition.ts",
            false,
            &tools[..],
        ),
        (
            "toolPolicyRegistrations",
            "ToolInterceptor",
            "../../agent/tool/pipeline-contract.ts",
            true,
            &policies[..],
        ),
    ] {
        m.import("import type", &[ty], path);
        let nullable = if optional { " | undefined" } else { "" };
        let chain = if optional { "?" } else { "" };
        let classify = if fields.iter().any(|(_, k)| matches!(k, Classifier)) {
            ", classify = false"
        } else {
            ""
        };
        let params = if fields.iter().any(|(_, k)| matches!(k, Position)) {
            "(item, id)"
        } else {
            "item"
        };
        m.line(&format!(
            "export const {name} = (items: readonly {ty}[]{nullable}{classify}) => items{chain}.map({params} => ({{"
        ));
        for (key, kind) in fields {
            let out = match kind {
                Required => format!("{key}: item.{key}"),
                Present => format!("{key}: item.{key} !== undefined"),
                TrueOnly => format!("...(item.{key} === true ? {{ {key}: true }} : {{}})"),
                Optional => format!("...(item.{key} === undefined ? {{}} : {{ {key}: item.{key} }})"),
                Position => format!("{key}: id"),
                Classifier => format!("{key}: classify || item.isConcurrencySafe !== undefined"),
            };
            m.line(&format!("  {out},"));
        }
        m.line("}))");
    }
}
