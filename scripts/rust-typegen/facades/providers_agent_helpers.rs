//! Agent helper facades: the combined tool catalog and mode controls, turn setup, user input and
//! mode facts, skill diagnostics, compaction and token budgets, and the completed history prefix.
//! Each forwards to the Rust `agentHelpers` glue with lazily read host hooks.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, forward, glue_class, surfaces};
use super::codex_surface::{code_table, hook_factory, verbatim};

#[path = "../../../rust/core/src/agent_mode/codes.rs"]
#[allow(dead_code)]
mod mode_codes;

const ACTION_PARAMS: &[Slot] = &[Slot::Action, Slot::Params];
const ACTION_THIS_PARAMS: &[Slot] = &[Slot::Action, Slot::Raw("this"), Slot::Params];

/// `agentGlue('agentHelpers', [action, ...params], hooks())`.
fn helper(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("agentHelpers")
        .layout(ACTION_PARAMS, Some("hooks()"))
}

fn member(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    helper(name, params, result, action)
        .layout(ACTION_THIS_PARAMS, Some("hooks()"))
        .method()
}

pub(super) fn control_catalog(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Type("ToolDefinition"), Type("ToolExecutionMode")],
        "../../tool/definition.ts",
    );
    link(module, false, &[Value("toolPolicy")], "../../tool/rust-tool.ts");
    link(module, false, &[Type("ToolCatalog")], "../../tool/registry.ts");
    link(module, false, &[Type("ToolSchema")], "../../../contract/index.ts");
    link(module, false, &[Value("agentGlue")], "../glue.ts");
    link(
        module,
        true,
        &[Value("shieldControlTools")],
        "../../../internal/rust-host/mode-interceptors.ts",
    );
    hook_factory(module, &["agentPolicy", "toolPolicy"]);
    let name = ("name", "string");
    let init = &[
        ("base", "ToolCatalog | undefined"),
        ("additions", "readonly ToolDefinition[]"),
    ];
    glue_class(
        module,
        "CombinedToolCatalog implements ToolCatalog",
        vec![
            member("constructor", init, "void", "catalog.init").constructor(),
            member("get", &[name], "ToolDefinition | undefined", "catalog.get"),
            member("has", &[name], "boolean", "catalog.has"),
            member("names", &[], "string[]", "catalog.names"),
            member("schemas", &[], "ToolSchema[]", "catalog.schemas"),
            member(
                "executionMode",
                &[name, ("args", "unknown")],
                "ToolExecutionMode",
                "catalog.executionMode",
            ),
        ],
    );
    verbatim(module, "export const combineTools = (base: ToolCatalog | undefined, additions: readonly ToolDefinition[]): ToolCatalog =>
  new CombinedToolCatalog(base, additions)");
}

pub(super) fn mode_policy(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("agentGlue")], "../glue.ts");
    let facts: Vec<_> = mode_codes::MODE_FACTS
        .iter()
        .map(|(name, fact)| (*name, *fact as u32))
        .collect();
    code_table(module, "ModeFact", &facts, true, true);
    module.line("");
    let deep: Vec<_> = mode_codes::DEEP_MODE_DECISIONS
        .iter()
        .map(|(name, code)| (*name, *code as u32))
        .collect();
    code_table(module, "DeepModeDecision", &deep, true, true);
    module.line("");
    let progress: Vec<_> = mode_codes::PROGRESS_DECISIONS
        .iter()
        .map(|(name, code)| (*name, *code as u32))
        .collect();
    code_table(module, "ProgressDecision", &progress, true, true);
    module.line("");
    module.line("type ModeReader = (fact: number) => number");
    module.line("type FactMap<Input> = Readonly<Record<number, (input: Input) => unknown>>");
    hook_factory(module, &["requireRustRuntime"]);
    let read = ("read", "ModeReader");
    helper(
        "observeModeFact",
        &[("facts", "FactMap<T>"), ("input", "T"), ("fact", "number")],
        "number",
        "mode.observe",
    )
    .generic()
    .emit(module);
    forward(
        module,
        ("deepModeDecision", "requireRustRuntime().deepModeDecision"),
        (&[read, ("limit", "number")], "number"),
        [None, None],
    );
    forward(
        module,
        (
            "agentModeCompletionGate",
            "requireRustRuntime().agentModeCompletionGate",
        ),
        (&[("basic", "boolean"), read], "boolean"),
        [None, None],
    );
    let reads = &[("exactlyOne", "() => boolean"), ("validSiblings", "() => boolean")];
    helper("validCompletionSubmission", reads, "boolean", "mode.submission").emit(module);
    forward(
        module,
        ("agentModeProgressGate", "requireRustRuntime().agentModeProgressGate"),
        (&[("candidate", "boolean"), read], "number"),
        [None, None],
    );
}

pub(super) fn mode_catalog(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("AgentMode"),
            Type("AgentRunEvent"),
            Type("DeepState"),
            Type("RunAgentOptions"),
        ],
        "./run-agent.ts",
    );
    link(module, false, &[Type("UserInputBroker")], "./user-input.ts");
    link(module, false, &[Type("ToolCatalog")], "../tool/registry.ts");
    link(module, false, &[Value("markControl")], "../tool/generated-control.ts");
    link(module, false, &[Value("readSpillTool")], "../tool/output-budget.ts");
    link(module, false, &[Value("userInputTool")], "./run-agent-input.ts");
    link(
        module,
        false,
        &[Value("combineTools"), Value("completionTool")],
        "./run-agent-support.ts",
    );
    link(module, false, &[Value("agentGlue")], "./glue.ts");
    verbatim(
        module,
        "interface ModeCatalogInput {
  mode: AgentMode
  history: RunAgentOptions['history']
  tools: ToolCatalog | undefined
  spillStore: RunAgentOptions['spillStore']
  broker: UserInputBroker | undefined
}",
    );
    hook_factory(
        module,
        &[
            "markControl",
            "readSpillTool",
            "userInputTool",
            "combineTools",
            "completionTool",
        ],
    );
    let input = ("input", "ModeCatalogInput");
    let params = &[
        input,
        ("state", "DeepState"),
        ("emit", "(event: AgentRunEvent) => Promise<void>"),
        (
            "run?",
            "{ waitMs: number | undefined; accounting: RunAgentOptions['accounting'] }",
        ),
    ];
    surfaces(
        module,
        vec![
            helper("modeCatalog", params, "ToolCatalog | undefined", "catalog.build"),
            helper("newDeepState", &[], "DeepState", "catalog.deepState"),
            helper(
                "compactionModeCatalog",
                &[input],
                "ToolCatalog | undefined",
                "catalog.compaction",
            )
            .docs(&["Compose the same mode controls for schema estimation outside an executing turn."]),
        ],
    );
}

pub(super) fn user_input_contract(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("userInputResponseProblem"),
            Type("UserInputQuestion"),
            Type("UserInputResponse"),
        ],
        "../user-input.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Value("agentGlue")], "../glue.ts");
    hook_factory(module, &["agentPolicy", "userInputResponseProblem"]);
    let params = &[
        ("response", "UserInputResponse"),
        ("questions", "readonly UserInputQuestion[]"),
    ];
    surfaces(
        module,
        vec![
            helper(
                "validateUserResponse",
                params,
                "UserInputResponse",
                "mode.validateResponse",
            ),
            helper(
                "parseUserInput",
                &[("raw", "unknown")],
                "{ readonly questions: readonly UserInputQuestion[] }",
                "mode.parseInput",
            ),
            helper(
                "requestUserInputSchema",
                &[],
                "Record<string, unknown>",
                "mode.inputSchema",
            ),
        ],
    );
}

pub(super) fn run_agent_setup(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Value("createUserMessage")], "../../message/index.ts");
    link(module, false, &[Type("RunTurnOptions")], "../loop/run-turn.ts");
    link(module, false, &[Type("TurnHooks")], "../loop/types.ts");
    link(module, false, &[Type("ToolCatalog")], "../tool/registry.ts");
    link(
        module,
        false,
        &[Type("RunAgentOptions"), Type("AgentMode"), Type("DeepState")],
        "./run-agent.ts",
    );
    link(module, false, &[Type("UserInputBroker")], "./user-input.ts");
    link(module, false, &[Value("shieldControlTools")], "./run-agent-support.ts");
    link(module, false, &[Value("agentGlue")], "./glue.ts");
    verbatim(
        module,
        "export type AgentTurnSetup = { options: RunAgentOptions; signal: AbortSignal; mode: AgentMode; deep: boolean
  broker: UserInputBroker | undefined; tools: ToolCatalog | undefined; hooks: TurnHooks | undefined
  state: DeepState; maxTurns: number | 'auto'
}",
    );
    hook_factory(module, &["agentPolicy", "createUserMessage", "shieldControlTools"]);
    helper(
        "buildAgentTurnOptions",
        &[("setup", "AgentTurnSetup")],
        "RunTurnOptions",
        "mode.turnOptions",
    )
    .emit(module);
}

pub(super) fn catalog_diagnostics(module: &mut Module) {
    let definition = [
        Value("MAX_SKILL_DIAGNOSTIC_ID_CHARS"),
        Value("SKILL_CANDIDATE_DIAGNOSTIC_CODE"),
        Type("SkillCandidateRejectionReason"),
        Type("SkillCatalogDiagnostic"),
    ];
    link(module, false, &definition, "./definition.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(
        module,
        "export type SkillDiagnosticObserver = (diagnostic: SkillCatalogDiagnostic) => void",
    );
    hook_factory(
        module,
        &["MAX_SKILL_DIAGNOSTIC_ID_CHARS", "SKILL_CANDIDATE_DIAGNOSTIC_CODE"],
    );
    let params = &[
        ("observer", "SkillDiagnosticObserver | undefined"),
        ("providerId", "string"),
        ("candidate", "unknown"),
        ("reason", "SkillCandidateRejectionReason"),
    ];
    let value = &[("value", "unknown")];
    surfaces(
        module,
        vec![
            helper("emitSkillCandidateDiagnostic", params, "void", "budget.diagnostic"),
            helper("candidateIdentifier", value, "string | undefined", "budget.candidateId"),
            helper("boundedIdentifier", value, "string | undefined", "budget.boundedId"),
        ],
    );
}

pub(super) fn compaction_budget(module: &mut Module) {
    link(
        module,
        false,
        &[Type("CallConfig"), Type("ResolvedModelInfo")],
        "../../contract/index.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Type("AgentCompactionConfig")],
        "./compaction-config.ts",
    );
    link(
        module,
        false,
        &[Value("defaultOutputTokens")],
        "../../runtime/model-metadata.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(
        module,
        "export interface ResolvedBudget {
  readonly thresholdTokens: number
  readonly retainTokens: number
}
type ModelBudget = { readonly contextWindow: number; readonly outputReserve: number }",
    );
    hook_factory(module, &["requireRustRuntime", "defaultOutputTokens"]);
    let budget = &[
        ("policy", "AgentCompactionConfig"),
        ("budget", "ModelBudget | null | undefined"),
        ("totalTokens", "number"),
    ];
    surfaces(
        module,
        vec![
            helper(
                "modelCompactionBudget",
                &[("config", "CallConfig"), ("info", "ResolvedModelInfo")],
                "ModelBudget | null",
                "budget.modelBudget",
            ),
            helper(
                "resolveCompactionBudget",
                budget,
                "ResolvedBudget | null",
                "budget.resolveBudget",
            ),
        ],
    );
}

pub(super) fn token_budget(module: &mut Module) {
    link(module, false, &[Type("ContentBlock")], "../../../message/index.ts");
    link(
        module,
        false,
        &[Value("requireToolRuntime"), Value("toolPolicy")],
        "../rust-tool.ts",
    );
    link(module, false, &[Value("utf16Units")], "../../../primitives/utf16.ts");
    link(module, false, &[Value("agentGlue")], "../../mode/glue.ts");
    hook_factory(module, &["requireToolRuntime", "toolPolicy", "utf16Units"]);
    surfaces(
        module,
        vec![
            helper("estimateTextTokens", &[("text", "string")], "number", "budget.estimate")
                .docs(&["Deterministic four-characters-per-token estimate, used to decide when to shorten output."]),
            helper(
                "estimateTextBlockTokens",
                &[("content", "readonly ContentBlock[]")],
                "number",
                "budget.estimateBlocks",
            )
            .docs(&["Estimated tokens of a tool result's text blocks; images are never shortened."]),
        ],
    );
    verbatim(
        module,
        "/** The result of shortening one oversized text. */
export interface TruncatedText {
  readonly text: string
  /** Estimated tokens the original held. */
  readonly originalTokens: number
}",
    );
    let window = &[("text", "string"), ("maxTokens", "number")];
    surfaces(
        module,
        vec![
            helper("truncateMiddleToTokens", window, "TruncatedText", "budget.truncate")
                .docs(&["Cut the middle out of a text to fit a token budget, with a marker stating how much left."]),
            helper("previewForSpill", window, "string", "budget.preview")
                .docs(&["The head/tail preview shown in place of a spilled result."]),
        ],
    );
}

pub(super) fn managed_history(module: &mut Module) {
    link(
        module,
        false,
        &[Type("HistoryEntry"), Type("HistorySnapshot")],
        "../history/index.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    hook_factory(module, &[]);
    helper(
        "completedHistoryPrefix",
        &[("snapshot", "HistorySnapshot")],
        "readonly HistoryEntry[]",
        "budget.historyPrefix",
    )
    .docs(&[
        "Copy the lead's conversation up to the last point it was complete: no tool call outstanding",
        "and no interrupted assistant turn. Empty when nothing has completed.",
    ])
    .emit(module);
}

fn loop_glue(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
}

pub(super) fn loop_descriptor_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Type("ToolDefinition"), Type("ToolExecutionResult")],
        "../tool/definition.ts",
    );
    link(
        module,
        false,
        &[
            Value("publicToolException"),
            Value("TOOL_ERROR_CODES"),
            Value("ToolError"),
        ],
        "../tool/errors.ts",
    );
    let nested = [
        Value("captureProgramGrants"),
        Type("NestedToolDescriptor"),
        Type("ProgramGrant"),
    ];
    link(module, false, &nested, "../tool/nested.ts");
    link(
        module,
        false,
        &[Value("outputSchemaSupported")],
        "../tool/output-schema-tree.ts",
    );
    link(module, false, &[Value("messageOf")], "./tool-call-support.ts");
    loop_glue(module);
    hook_factory(
        module,
        &[
            "agentPolicy",
            "captureProgramGrants",
            "outputSchemaSupported",
            "ToolError",
            "TOOL_ERROR_CODES",
            "publicToolException",
            "messageOf",
        ],
    );
    let programs = ("programs", "ReadonlyMap<string, ProgramGrant> | undefined");
    let refusal = "{ readonly ok: false; readonly code: string; readonly message: string }";
    surfaces(
        module,
        vec![
            helper(
                "validPrograms",
                &[programs],
                "ReadonlyMap<string, ProgramGrant>",
                "loop.validPrograms",
            ),
            helper(
                "describe",
                &[("definition", "ToolDefinition")],
                "NestedToolDescriptor",
                "loop.describe",
            ),
            helper(
                "refuse",
                &[("code", "string"), ("message", "string")],
                refusal,
                "loop.refuse",
            ),
            helper(
                "checkpointFailure",
                &[("error", "unknown"), ("publicOnly?", "boolean")],
                "ToolExecutionResult",
                "loop.checkpointFailure",
            ),
        ],
    );
}

pub(super) fn loop_retry_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("resolveRetryPolicy")],
        "../../contract/retry-policy.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Value("agentTask")],
        "../../internal/rust-host/agent-task.ts",
    );
    link(
        module,
        false,
        &[Value("numberFact")],
        "../../internal/rust-host/leaf.ts",
    );
    link(module, false, &[Type("RequestErrorContext")], "./event-types.ts");
    link(module, false, &[Type("RequestRetryOptions")], "./request-retry.ts");
    loop_glue(module);
    hook_factory(
        module,
        &["resolveRetryPolicy", "agentPolicy", "agentTask", "numberFact"],
    );
    let result = "(context: RequestErrorContext) => Promise<'retry' | 'fail'>";
    helper(
        "retryHost",
        &[("options?", "RequestRetryOptions")],
        result,
        "loop.retryHost",
    )
    .emit(module);
}

pub(super) fn loop_output_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("numberFact")],
        "../../internal/rust-host/leaf.ts",
    );
    link(module, false, &[Type("ToolExecutionResult")], "../tool/definition.ts");
    link(
        module,
        false,
        &[Value("estimateTextBlockTokens")],
        "../tool/output-budget.ts",
    );
    link(
        module,
        false,
        &[Type("ToolCallRequest")],
        "../tool/pipeline-contract.ts",
    );
    link(module, false, &[Type("RunToolCallsOptions")], "./schedule-host.ts");
    loop_glue(module);
    hook_factory(module, &["numberFact", "estimateTextBlockTokens"]);
    let params = &[
        ("options", "RunToolCallsOptions"),
        ("call", "ToolCallRequest"),
        ("result", "ToolExecutionResult"),
        ("allowSpill?", "boolean"),
    ];
    helper(
        "boundOutput",
        params,
        "Promise<ToolExecutionResult>",
        "loop.boundOutput",
    )
    .emit(module);
}

pub(super) fn optimizer_support(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Type("Message")], "../../message/index.ts");
    link(
        module,
        false,
        &[Type("ContextOptimizerOptions")],
        "./context-optimizer-types.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(
        module,
        "export interface OptimizerConfig {
  threshold: number
  summaryBytes: number
  fullRequests: number
  maxObservations: number
  maxMilestones: number
  reductionThreshold: number
  store: ContextOptimizerOptions['store']
  archive: ContextOptimizerOptions['archive']
  reducer: ContextOptimizerOptions['reducer']
  log: ContextOptimizerOptions['log']
}",
    );
    hook_factory(module, &["agentPolicy"]);
    surfaces(
        module,
        vec![
            helper(
                "balanced",
                &[("messages", "readonly Message[]")],
                "boolean",
                "optimizer.balanced",
            ),
            helper(
                "optimizerConfig",
                &[("options", "ContextOptimizerOptions")],
                "OptimizerConfig",
                "optimizer.config",
            ),
        ],
    );
}

pub(super) fn turn_hooks(module: &mut Module) {
    link(module, false, &[Type("RunTurnOptions")], "./types.ts");
    link(
        module,
        false,
        &[Value("driveTurnHook")],
        "../../../internal/rust-host/turn-hook.ts",
    );
    link(
        module,
        true,
        &[Value("driveTurnHook as runHook")],
        "../../../internal/rust-host/turn-hook.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Value("agentGlue")], "../../mode/glue.ts");
    hook_factory(module, &["agentPolicy", "driveTurnHook"]);
    let optional = &[
        ("hook", "((...args: TArgs) => TResult | Promise<TResult>) | undefined"),
        ("args", "TArgs"),
        ("options", "RunTurnOptions"),
        ("scope", "{ signal: AbortSignal; name: string }"),
    ];
    surfaces(
        module,
        vec![
            helper(
                "hookTimeout",
                &[("value", "number | 'auto' | undefined")],
                "number | undefined",
                "turnHook.timeout",
            ),
            helper(
                "runOptionalHook",
                optional,
                "Promise<Awaited<TResult> | undefined>",
                "turnHook.optional",
            )
            .type_param("TArgs")
            .generic_bound("readonly unknown[]")
            .trailing_generics(&["TResult"]),
        ],
    );
}
