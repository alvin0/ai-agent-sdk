//! More core forwarding facades: mode completion, skill providers and tool helpers, turn outcome
//! and retry, tool results, history indexes, output schema trees, memory rendering, team
//! observation and mailbox, replay windows and the spill reader tool.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, forward, glue_class, hooks, surfaces};
use super::codex_surface::{comment, verbatim};

const ACTION_PARAMS: &[Slot] = &[Slot::Action, Slot::Params];
const ACTION_HOOKS_PARAMS: &[Slot] = &[Slot::Action, Slot::Hooks, Slot::Params];
const ACTION_THIS_PARAMS: &[Slot] = &[Slot::Action, Slot::Raw("this"), Slot::Params];

fn agent(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation(family)
        .layout(ACTION_PARAMS, Some("hooks"))
}

fn core(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation(family)
        .layout(ACTION_HOOKS_PARAMS, None)
}

fn rust_runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
}

/// `agentGlue(family, [...params], hooks)` with no action name.
fn agent_plain(family: &'static str, name: &'static str, params: Params, result: &'static str) -> Surface {
    agent(family, name, params, result, "").layout(&[Slot::Params], Some("hooks"))
}

/// `requireRustRuntime().coreJsGlue(family, [action, ...params])`.
fn core_plain(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    core(family, name, params, result, action).layout(ACTION_PARAMS, None)
}

pub(super) fn mode_completion(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../glue.ts");
    link(module, false, &[Value("AGENT_CONTROL_TOOLS")], "../control-tools.ts");
    link(module, false, &[Type("TurnOutcome")], "../../loop/types.ts");
    link(module, false, &[Type("History")], "../../history/history.ts");
    link(
        module,
        false,
        &[Value("answeredWithImage")],
        "../../loop/turn/content.ts",
    );
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../../tool/definition.ts",
    );
    link(module, false, &[Type("ToolCatalog")], "../../tool/registry.ts");
    let run_agent = [
        Type("AgentMode"),
        Type("RunAgentOptions"),
        Type("CompletionSubmission"),
        Type("DeepState"),
    ];
    link(module, false, &run_agent, "../run-agent.ts");
    link(module, false, &[Value("invalidateDraftAfterSteering")], "./marker.ts");
    hooks(
        module,
        &[
            "name: AGENT_CONTROL_TOOLS.complete",
            "defineTool",
            "answeredWithImage",
            "invalidateDraftAfterSteering",
        ],
    );
    let completion = |name, params, result, action| agent("modeCompletion", name, params, result, action);
    let state = ("state", "DeepState");
    let tool = &[
        state,
        ("history", "RunAgentOptions['history']"),
        ("tools?", "ToolCatalog"),
    ];
    let eligible = &[
        ("mode", "AgentMode"),
        ("terminal", "TurnOutcome"),
        state,
        ("history?", "Pick<History, 'entries'>"),
    ];
    surfaces(
        module,
        vec![
            completion("acceptedCompletionInstruction", &[state], "string", "instruction"),
            completion("completionTool", tool, "ToolDefinition<CompletionSubmission>", "tool"),
            completion(
                "completionFromResult",
                &[("value", "unknown")],
                "CompletionSubmission",
                "fromResult",
            ),
            completion(
                "parseCompletion",
                &[("raw", "unknown")],
                "CompletionSubmission",
                "parse",
            ),
            completion("isAgentCompletionEligible", eligible, "boolean", "eligible"),
        ],
    );
}

pub(super) fn skill_provider_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../../errors/agent-sdk-error.ts",
    );
    let data = [
        Value("arrayData"),
        Value("boundedText"),
        Value("objectValue"),
        Value("ownData"),
    ];
    link(module, false, &data, "../../../capability/common/data.ts");
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../../../errors/capability-identity.ts",
    );
    link(
        module,
        false,
        &[Value("runCoreCapabilityMaybeAsync")],
        "../../../platform/capability-operation.ts",
    );
    link(
        module,
        false,
        &[Value("validateSkillId"), Value("validateSkillSource")],
        "../definition.ts",
    );
    link(
        module,
        false,
        &[Value("SKILL_PROVIDER_API_VERSION"), Value("SKILL_PROVIDER_LIMITS")],
        "./config.ts",
    );
    let types = [
        Type("CapturedSkillProviderPlugin"),
        Type("SkillProviderPlugin"),
        Type("SkillProviderPluginDefinition"),
        Type("RuntimeSkillSource"),
    ];
    link(module, false, &types, "./types.ts");
    let names = [
        "AgentSdkError",
        "arrayData",
        "boundedText",
        "objectValue",
        "ownData",
        "capabilityIdentityError",
        "runCoreCapabilityMaybeAsync",
        "validateSkillId",
        "validateSkillSource",
        "version: SKILL_PROVIDER_API_VERSION",
        "identityBytes: SKILL_PROVIDER_LIMITS.identityBytes",
        "maxProviders: SKILL_PROVIDER_LIMITS.providers",
    ];
    hooks(module, &names);
    let run = |name, params, result, action| core("skillProviderDefinition", name, params, result, action);
    let value = ("value", "unknown");
    surfaces(
        module,
        vec![
            run(
                "defineSkillProviderPlugin",
                &[("provider", "SkillProviderPluginDefinition")],
                "SkillProviderPlugin",
                "provider",
            )
            .extra(&["false"]),
            run(
                "captureSkillProviderPlugin",
                &[value, ("requireMarker = true", "boolean")],
                "CapturedSkillProviderPlugin",
                "provider",
            ),
            run(
                "captureSkillProviderPlugins",
                &[value],
                "readonly CapturedSkillProviderPlugin[]",
                "providers",
            ),
            run(
                "captureRuntimeSkillSources",
                &[value],
                "readonly RuntimeSkillSource[]",
                "sources",
            ),
        ],
    );
}

pub(super) fn tool_result_host(module: &mut Module) {
    link(module, false, &[Value("detachedFrozen")], "../../primitives/index.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("ToolError")], "../tool/errors.ts");
    link(module, false, &[Type("ToolExecutionResult")], "../tool/definition.ts");
    link(module, false, &[Type("AgentEvent")], "./event-types.ts");
    link(module, false, &[Type("RunToolCallsOptions")], "./schedule-host.ts");
    verbatim(
        module,
        "export type ToolCallHost = Pick<RunToolCallsOptions, 'catalog' | 'history' | 'position' | 'publicErrorsOnly'
  | 'logger' | 'interceptors' | 'approvals' | 'emit' | 'checkpoint' | 'accounting'>",
    );
    hooks(module, &["detachedFrozen", "ToolError"]);
    let host = |name, params, result, action| agent("toolResultHost", name, params, result, action);
    let error = &[("error", "unknown")];
    let teardown = &[
        ("tool", "string"),
        ("stage", "string"),
        ("timeoutMs", "number"),
        ("cause", "unknown"),
    ];
    surfaces(
        module,
        vec![
            host(
                "immutableResult",
                &[("result", "ToolExecutionResult"), ("maximum", "number")],
                "ToolExecutionResult",
                "snapshot",
            ),
            host("serializedBytes", &[("value", "unknown")], "number", "bytes"),
            host("teardownFailure", teardown, "ToolError", "teardown"),
            host(
                "emitEvent",
                &[("options", "ToolCallHost"), ("event", "AgentEvent")],
                "Promise<void>",
                "emit",
            ),
            host("errorCode", error, "string", "code"),
            host("messageOf", error, "string", "message"),
            host("now", &[], "string", "now"),
        ],
    );
}

pub(super) fn output_schema_tree(module: &mut Module) {
    link(
        module,
        false,
        &[Type("JsonObject"), Type("JsonValue")],
        "../../primitives/index.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(
        module,
        "export type OutputSchemaVerdict = 'valid' | 'invalid' | 'unsupported'",
    );
    let names = [
        "stringify: JSON.stringify",
        "arrayMap: Array.prototype.map",
        "arraySort: Array.prototype.sort",
        "arraySpecies: Object.getOwnPropertyDescriptor(Array, Symbol.species)?.get",
    ];
    hooks(module, &names);
    let tree = |name, params, result, action| agent("outputSchemaTree", name, params, result, action);
    surfaces(
        module,
        vec![
            tree(
                "markCapturedOutputSchema",
                &[("schema", "JsonObject")],
                "void",
                "capture",
            ),
            tree(
                "checkOutputSchema",
                &[("schema", "JsonValue"), ("value", "JsonValue")],
                "OutputSchemaVerdict",
                "check",
            ),
            tree(
                "outputSchemaSupported",
                &[("schema", "JsonValue")],
                "boolean",
                "supported",
            ),
        ],
    );
}

pub(super) fn memory_render(module: &mut Module) {
    rust_runtime(module);
    verbatim(
        module,
        "export const MEMORY_PRIORITY = Object.freeze({
  objective: 0,
  constraint: 1,
  decision: 2,
  'next-step': 3,
  progress: 4,
  fact: 5,
})

type AgentMemoryKind = keyof typeof MEMORY_PRIORITY

interface AgentMemoryItem {
  readonly id: string
  readonly kind: AgentMemoryKind
  readonly content: string
  readonly createdAt: string
}",
    );
    let params = &[
        ("records", "ReadonlyMap<string, AgentMemoryItem>"),
        ("maxChars", "number"),
    ];
    core("memoryRender", "renderMemory", params, "string", "")
        .layout(&[Slot::Params], None)
        .emit(module);
}

pub(super) fn rust_observation_host(module: &mut Module) {
    let observation = [
        Value("NOOP_OBSERVATION_PORT"),
        Value("addUsageCounters"),
        Type("ObservationEvent"),
    ];
    link(module, false, &observation, "../../observation/index.ts");
    link(module, false, &[Value("deepCloneFreeze")], "./common.ts");
    link(
        module,
        false,
        &[Value("progressActivity")],
        "./team-progress-internal.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(
        module,
        false,
        &[Type("TeamObservedSessionOptions")],
        "./team-observation.ts",
    );
    link(
        module,
        false,
        &[Type("TeamTimelineData"), Type("TeamTimelineEvent")],
        "./team-timeline.ts",
    );
    verbatim(
        module,
        "interface ObservationBinding {
  call<T>(op: string, input?: unknown, original?: ObservationEvent | TeamTimelineData): T
  record(data: TeamTimelineData): void
  bind(value: object): void
  options<T extends TeamObservedSessionOptions>(member: string, options: T): T
}",
    );
    hooks(
        module,
        &[
            "NOOP_OBSERVATION_PORT",
            "addUsageCounters",
            "deepCloneFreeze",
            "progressActivity",
        ],
    );
    let params = &[
        ("teamId", "string"),
        ("emit", "(event: TeamTimelineEvent) => void"),
        ("listening", "() => boolean"),
        (
            "ancestry",
            "{ readonly parentTeamId?: string; readonly depth?: number }",
        ),
        ("owner?", "object"),
    ];
    agent_plain("teamObservation", "connectObservation", params, "ObservationBinding").emit(module);
}

pub(super) fn request_retry(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../../mode/glue.ts");
    link(module, false, &[Type("TurnOutcome")], "../types.ts");
    link(module, false, &[Type("modelRound")], "./model-round.ts");
    link(module, false, &[Value("accountingUsageStop")], "./usage-stop.ts");
    link(module, false, &[Value("runOptionalHook")], "./hooks.ts");
    link(
        module,
        false,
        &[Value("MAX_FREE_REQUEST_RETRIES"), Type("FinalRoundContext")],
        "./final-round.ts",
    );
    verbatim(
        module,
        "type Round = Awaited<ReturnType<typeof modelRound>>
type RetryContext = {
  finalContext: FinalRoundContext; workSteps: () => number; limit: number; commitRound: () => Promise<void>
}",
    );
    hooks(
        module,
        &["accountingUsageStop", "runOptionalHook", "MAX_FREE_REQUEST_RETRIES"],
    );
    let retry = |name, params, result, errored| {
        agent_plain("workRequestRetry", name, params, result).layout(&[Slot::Raw(errored), Slot::Params], Some("hooks"))
    };
    let round = ("round", "Round");
    let step = ("step", "number");
    surfaces(
        module,
        vec![
            retry(
                "requestRetryDecision",
                &[("ctx", "FinalRoundContext"), round, step],
                "Promise<unknown>",
                "false",
            ),
            retry(
                "retryErroredRound",
                &[("retry", "RetryContext"), round, step],
                "Promise<TurnOutcome['reason'] | 'retry'>",
                "true",
            ),
        ],
    );
}

pub(super) fn team_mailbox(module: &mut Module) {
    link(module, false, &[Type("AgentMessageRecord")], "./types.ts");
    link(module, false, &[Value("deepCloneFreeze")], "./common.ts");
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    hooks(module, &["deepCloneFreeze", "requireTeamRuntime"]);
    let mailbox = |name, params, result, action| agent("teamMailbox", name, params, result, action);
    mailbox("evictsOldest", &[("overflow", "unknown")], "boolean", "evictsOldest")
        .layout(&[Slot::Action, Slot::Raw("undefined"), Slot::Params], Some("hooks"))
        .emit(module);
    let member = |name, params, result| {
        mailbox(name, params, result, name)
            .layout(ACTION_THIS_PARAMS, Some("hooks"))
            .method()
    };
    let init = &[
        ("maxMessages", "number"),
        ("maxBytes", "number"),
        ("evict = false", "boolean"),
    ];
    glue_class(
        module,
        "TeamMailbox",
        vec![
            mailbox("constructor", init, "void", "init")
                .layout(ACTION_THIS_PARAMS, Some("hooks"))
                .constructor(),
            member("reserve", &[("contentBytes", "number")], "() => void"),
            member(
                "accept",
                &[("record", "AgentMessageRecord"), ("retainedBytes", "number")],
                "void",
            ),
            member("messages", &[], "readonly AgentMessageRecord[]"),
            member("clear", &[], "void"),
        ],
    );
}

pub(super) fn summary_replay_windows(module: &mut Module) {
    rust_runtime(module);
    link(module, false, &[Type("CharacterBudget")], "./compaction-content.ts");
    verbatim(module, "export const replayBudgets = new WeakSet<CharacterBudget>()");
    let windows = |name, params, result, action| core_plain("compactionWindows", name, params, result, action);
    let bounded = &[
        ("value", "string"),
        ("maxChars", "number"),
        ("budget", "CharacterBudget"),
    ];
    surfaces(
        module,
        vec![
            windows(
                "createReplayCharacterBudget",
                &[("remaining", "number")],
                "CharacterBudget",
                "budget",
            )
            .extra(&["undefined", "undefined", "replayBudgets"]),
            windows("boundedText", bounded, "string", "text"),
            windows("boundedToolArguments", bounded, "string", "arguments"),
        ],
    );
}

pub(super) fn read_spill_tool(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../../mode/glue.ts");
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../definition.ts",
    );
    link(module, false, &[Type("SpillStore")], "./types.ts");
    verbatim(
        module,
        "/** The name the retrieval tool is registered under. */
export const SPILL_TOOL_NAME = 'read_tool_output'

interface ReadSpillArgs {
  readonly locator: string
  readonly offset?: number
  readonly limit?: number
  readonly pattern?: string
}",
    );
    let params = &[("store", "SpillStore"), ("defaultLimit?", "number")];
    agent_plain(
        "readSpillTool",
        "readSpillTool",
        params,
        "ToolDefinition<ReadSpillArgs>",
    )
    .layout(&[Slot::Params], Some("{ defineTool, SPILL_TOOL_NAME }"))
    .docs(&["Create the tool that reads back or searches retained spill output."])
    .emit(module);
}

pub(super) fn skill_tool_helpers(module: &mut Module) {
    rust_runtime(module);
    link(module, false, &[Type("SkillCatalog")], "./catalog.ts");
    link(
        module,
        false,
        &[Type("SkillDefinition"), Type("SkillLookupOptions")],
        "./definition.ts",
    );
    let run = |name, params, result, action| core_plain("skillTools", name, params, result, action);
    let activate = &[
        ("catalog", "SkillCatalog"),
        ("id", "string"),
        ("lookup", "SkillLookupOptions"),
    ];
    let chunk = &[("content", "string"), ("offset", "number"), ("maxChars", "number")];
    surfaces(
        module,
        vec![
            run("activateModelSkill", activate, "Promise<SkillDefinition>", "activate"),
            run(
                "renderSkill",
                &[("skill", "SkillDefinition"), ("maxManifestChars", "number")],
                "string",
                "render",
            ),
            run("utf16Units", &[("value", "string")], "number[]", "units"),
            run("resourceChunk", chunk, "string", "chunk"),
            run(
                "readSkillToolField",
                &[("input", "object"), ("kind", "string"), ("key", "string")],
                "unknown",
                "field",
            ),
            run(
                "parseArguments",
                &[("tool", "string"), ("raw", "unknown")],
                "T",
                "parse",
            )
            .generic(),
        ],
    );
}

pub(super) fn program_grant(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("isTopLevelControl")], "../mode/control-tools.ts");
    link(module, false, &[Value("isGeneratedControl")], "./generated-control.ts");
    let data = [
        Value("arrayData"),
        Value("boundedText"),
        Value("objectValue"),
        Value("ownData"),
    ];
    link(module, false, &data, "../../capability/common/data.ts");
    link(module, false, &[Type("ToolDefinition")], "./definition.ts");
    link(module, false, &[Type("ToolCatalog")], "./registry.ts");
    verbatim(
        module,
        "export type GrantEntry = string | { readonly source: string }
export type GrantAllow = readonly GrantEntry[]
export const sourceOfTool = new WeakMap<ToolDefinition, string>()
const defaultSelectors = new WeakSet<object>()
const inherited = new WeakSet<object>()
export function inheritedScope(value: object): boolean { return inherited.has(value) }
export function usesDefaultProgramSource(entry: object): boolean { return defaultSelectors.has(entry) }
export const codeModeSourceIds = Symbol('code mode source ids')
export const codeModeRoleTools = Symbol('code mode role tools')
export const grantConstraints = Symbol('program grant constraints')
export const inheritedHidden = Symbol('agent code-only grant')
export interface GrantScope {
  readonly [inheritedHidden]?: GrantAllow
  readonly allow: GrantAllow
  readonly [grantConstraints]?: readonly GrantAllow[]
}",
    );
    let names = [
        "isTopLevelControl",
        "isGeneratedControl",
        "arrayData",
        "boundedText",
        "objectValue",
        "ownData",
        "sourceOfTool",
        "grantConstraints",
        "defaultSelectors",
        "inherited",
    ];
    hooks(module, &names);
    let grant = |name, params, result, action| agent("programGrant", name, params, result, action);
    let resolve = &[
        ("scope", "GrantScope"),
        ("catalog", "ToolCatalog | undefined"),
        ("programs", "ReadonlySet<string>"),
        ("candidate?", "string"),
    ];
    let tools = &[("tools", "ReadonlyMap<string, ToolDefinition | undefined>")];
    surfaces(
        module,
        vec![
            grant(
                "defaultSource",
                &[("source", "string")],
                "Readonly<{ source: string }>",
                "selector",
            ),
            grant(
                "inheritedAllow",
                &[("entries", "GrantAllow")],
                "GrantAllow",
                "inherited",
            ),
            grant("captureAllow", &[("value", "unknown")], "GrantAllow", "capture"),
            grant(
                "mayNarrow",
                &[("entry", "GrantEntry"), ("base", "GrantAllow")],
                "boolean",
                "narrow",
            ),
            grant(
                "resolveGrant",
                resolve,
                "Map<string, ToolDefinition | undefined>",
                "resolve",
            )
            .docs(&["Literal order comes from the grant, source order from the effective catalog."]),
            grant(
                "grantSizeError",
                tools,
                "{ code: string; message: string } | undefined",
                "size",
            ),
        ],
    );
}

pub(super) fn mode_marker(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../glue.ts");
    link(
        module,
        false,
        &[Value("createMessage"), Type("Message")],
        "../../../message/index.ts",
    );
    link(
        module,
        false,
        &[Value("canonicalHistoryEntries")],
        "../../history/history.ts",
    );
    link(
        module,
        false,
        &[Value("indexedTaskChange"), Value("usesRawHistorySnapshots")],
        "../../history/journal-indexes.ts",
    );
    link(module, false, &[Type("TurnOutcome")], "../../loop/types.ts");
    link(
        module,
        false,
        &[Type("RunAgentOptions"), Type("DeepState")],
        "../run-agent.ts",
    );
    let names = [
        "createMessage",
        "canonicalHistoryEntries",
        "indexedTaskChange",
        "usesRawHistorySnapshots",
        "historySlice: Array.prototype.slice",
        "historySome: Array.prototype.some",
        "sourceIncludes: Array.prototype.includes",
        "arraySpecies: Object.getOwnPropertyDescriptor(Array, Symbol.species)?.get",
    ];
    hooks(module, &names);
    let marker = |name, params, result, action| agent("modeMarker", name, params, result, action);
    let state = ("state", "DeepState");
    let outcome = &[("outcome", "TurnOutcome"), state];
    let history = ("history", "RunAgentOptions['history']");
    let latest = "ReturnType<RunAgentOptions['history']['entries']>[number] | undefined";
    let restore = &[history, ("replacement", "Message"), ("cut = false", "boolean")];
    surfaces(
        module,
        vec![
            marker(
                "soleText",
                &[("content", "readonly Message['content'][number][]")],
                "string | undefined",
                "soleText",
            ),
            marker("isMarkerPrefix", &[("text", "string")], "boolean", "prefix"),
            marker("markerFallbackText", &[state], "string", "fallback"),
            marker("exactMarkerOutcome", outcome, "TurnOutcome", "exact"),
            marker("keptAnswerOutcome", outcome, "TurnOutcome", "outcome"),
            marker(
                "keptAnswerMessage",
                &[("draftAnswer", "string"), ("content?", "Message['content']")],
                "Message",
                "message",
            ),
            marker("latestAssistantEntry", &[history], latest, "latest"),
            marker("restoreKeptAnswer", restore, "void", "restore"),
            marker(
                "taskChangedSince",
                &[history, ("seq", "number | undefined")],
                "boolean",
                "changed",
            ),
            marker("invalidateDraftAfterSteering", &[state, history], "void", "invalidate"),
        ],
    );
}

pub(super) fn token_estimator(module: &mut Module) {
    comment(
        module,
        &["Provider-neutral deterministic context estimator used by compaction policy."],
        0,
    );
    link(module, false, &[Type("ModelToolSchema")], "../../contract/index.ts");
    link(
        module,
        false,
        &[Type("ContentBlock"), Type("Message")],
        "../../message/index.ts",
    );
    rust_runtime(module);
    link(
        module,
        false,
        &[Value("readDetachedTextLengths")],
        "./token-estimator-host.ts",
    );
    verbatim(
        module,
        "const arrayReduce = Array.prototype.reduce
type ContextEstimateInput = Parameters<typeof estimateContextTokens>[0]",
    );
    let estimate = |name, params, result, action| {
        core_plain("contextEstimator", name, params, result, action).layout(
            &[
                Slot::Action,
                Slot::Params,
                Slot::Raw("arrayReduce"),
                Slot::Raw("requireRustRuntime().estimateContextCostPacked !== undefined"),
                Slot::Raw("readDetachedTextLengths"),
            ],
            None,
        )
    };
    let input = "{ readonly system?: string; readonly messages: readonly Message[]; readonly tools?: readonly ModelToolSchema[] }";
    surfaces(
        module,
        vec![
            estimate("estimateContextTokens", &[("input", input)], "number", "total"),
            estimate(
                "measureContextWithEstimates",
                &[("input", "ContextEstimateInput")],
                "{ total: number; estimates: Float64Array }",
                "measured",
            ),
            estimate(
                "estimateMessageTokens",
                &[("message", "Message | undefined")],
                "number",
                "message",
            ),
            estimate("estimateBlockTokens", &[("block", "ContentBlock")], "number", "block"),
        ],
    );
}

pub(super) fn compaction_checkpoint(module: &mut Module) {
    rust_runtime(module);
    link(module, false, &[Value("systemRandomId")], "../../platform/adapter.ts");
    link(module, false, &[Type("Message")], "../../message/index.ts");
    link(module, false, &[Type("History")], "../history/history.ts");
    link(
        module,
        false,
        &[Type("CompactionBackoffReason")],
        "../loop/event-types.ts",
    );
    link(module, false, &[Type("CompactionSummary")], "./compaction-summary.ts");
    verbatim(module, "export const PRESSURE_BACKOFF_STEPS = 4");
    forward(
        module,
        ("newCompactionId", "systemRandomId"),
        (&[], "string"),
        [None, None],
    );
    let checkpoint = |name, params, result, action| core_plain("compactionCheckpoint", name, params, result, action);
    let input = "{ compactionId: string; summarized: CompactionSummary; \
                 shadowedSeqs: readonly number[]; totalBefore: number; estimatedTokensAfter: number; \
                 thresholdTokens: number | undefined; estimatedNonCompactableTokens: number; \
                 pressureBackoff: CompactionBackoffReason | undefined }";
    let error = &[("error", "unknown")];
    surfaces(
        module,
        vec![
            checkpoint("errorMessage", error, "string", "errorMessage"),
            checkpoint("errorCode", error, "string | undefined", "errorCode"),
            checkpoint(
                "appendCheckpoint",
                &[("history", "History"), ("checkpoint", "Message"), ("input", input)],
                "void",
                "append",
            ),
        ],
    );
}

pub(super) fn tool_prune_windows(module: &mut Module) {
    link(module, false, &[Type("TextBlock")], "../../message/index.ts");
    link(
        module,
        false,
        &[Type("RustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    verbatim(
        module,
        "export const TOOL_PRUNE_MARKER = '\\n…[tool result pruned for context]…\\n'
export type StoredToolPruning = {
  readonly before: number
  readonly after: number
  readonly cut: (text: string) => string
}",
    );
    let params = &[
        ("-runtime", "RustRuntime"),
        ("blocks", "readonly TextBlock[]"),
        ("maxChars", "number"),
    ];
    Surface::new(
        "planStoredToolPruning",
        params,
        "StoredToolPruning | null | undefined",
        "prune",
    )
    .bridge("", "runtime.coreJsGlue")
    .operation("compactionWindows")
    .layout(ACTION_PARAMS, None)
    .emit(module);
}

pub(super) fn assistant_tool_ids(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireAgentRuntime")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Type("HistoryEntry")], "./types.ts");
    verbatim(
        module,
        "const journals = new WeakMap()
export const assistantIdHooks = { journals, requireAgentRuntime }",
    );
    let ids = |name, params, result, action, slots| {
        Surface::new(name, params, result, action)
            .bridge("requireAgentRuntime", "coreJsGlue")
            .operation("assistantToolIds")
            .layout(slots, None)
    };
    let history = ("history", "object");
    let journal: &[Slot] = &[Slot::Action, Slot::Raw("journals"), Slot::Params];
    let record: &[Slot] = &[
        Slot::Action,
        Slot::Raw("journals"),
        Slot::Params,
        Slot::Raw("requireAgentRuntime"),
    ];
    let entry = &[history, ("entry", "HistoryEntry"), ("position", "number")];
    surfaces(
        module,
        vec![
            ids("trackAssistantIds", &[history], "void", "track", journal),
            ids("recordAssistantIds", entry, "void", "record", record),
            ids(
                "assistantIdSnapshot",
                &[history],
                "((id: string) => boolean) | undefined",
                "snapshot",
                journal,
            )
            .docs(&["Pin a committed prefix before evaluating the new round's tool-call getters."]),
        ],
    );
}

pub(super) fn catalog_revision(module: &mut Module) {
    link(module, false, &[Type("JsonValue")], "../../primitives/index.ts");
    rust_runtime(module);
    verbatim(module, "const capturedLocators = new WeakSet<object>()");
    let revision = |name, params, result, action, slots| {
        Surface::new(name, params, result, action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("skillRevision")
            .layout(slots, None)
    };
    let mark: &[Slot] = &[
        Slot::Action,
        Slot::Raw("capturedLocators"),
        Slot::Params,
        Slot::Raw("undefined"),
        Slot::Raw("undefined"),
    ];
    let captured: &[Slot] = &[
        Slot::Action,
        Slot::Raw("capturedLocators"),
        Slot::Params,
        Slot::Raw("undefined"),
    ];
    let general: &[Slot] = &[
        Slot::Raw("method"),
        Slot::Raw("capturedLocators"),
        Slot::Raw("left"),
        Slot::Raw("right"),
        Slot::Raw("resource"),
    ];
    let pair = &[("left", "JsonValue | undefined"), ("right", "JsonValue | undefined")];
    let any = &[
        ("method", "string"),
        ("left", "unknown"),
        ("right?", "unknown"),
        ("resource?", "unknown"),
    ];
    surfaces(
        module,
        vec![
            revision(
                "markCapturedLocator",
                &[("locator", "JsonValue")],
                "JsonValue",
                "mark",
                mark,
            ),
            revision("sameCapturedLocator", pair, "boolean | undefined", "captured", captured),
            revision("skillRevision", any, "unknown", "", general),
        ],
    );
}

pub(super) fn model_metadata(module: &mut Module) {
    link(
        module,
        false,
        &[Value("captureModel"), Value("captureCall")],
        "../internal/rust-host/catalog-window.ts",
    );
    link(module, false, &[Type("ModelAdapter")], "../contract/adapter.ts");
    link(module, false, &[Type("CallConfig")], "../contract/call-config.ts");
    link(
        module,
        false,
        &[Type("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    let info = [
        Type("ModelCatalogSnapshot"),
        Type("ModelContext"),
        Type("ModelInfo"),
        Type("ModelModality"),
        Type("ResolvedModelInfo"),
        Type("RuntimeDefaults"),
    ];
    link(module, false, &info, "../contract/model-info.ts");
    link(module, false, &[Value("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("freezeMessage")], "../message/message.ts");
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    verbatim(
        module,
        "/** Last-resort context capacity when no model, route, or runtime supplies one. */
export const DEFAULT_CONTEXT_WINDOW = 200_000
/** Last-resort accepted input modalities. */
export const DEFAULT_INPUT_MODALITIES = Object.freeze(['text', 'image', 'document'] as const)",
    );
    hooks(
        module,
        &[
            "ModelError",
            "freezeMessage",
            "deepFreeze",
            "DEFAULT_CONTEXT_WINDOW",
            "DEFAULT_INPUT_MODALITIES",
        ],
    );
    let metadata = |name, params, result, action| {
        Surface::new(name, params, result, action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("modelMetadata")
            .inline_hooks()
    };
    let provider = ("provider", "string");
    let limits = [("maxModels", "number"), ("maxBytes", "number")];
    let catalog = &[provider, ("models", "readonly ModelInfo[]"), limits[0], limits[1]];
    let snapshot = &[provider, ("snapshot", "ModelCatalogSnapshot"), limits[0], limits[1]];
    let normalize = &[
        provider,
        ("model", "string"),
        ("info", "ResolvedModelInfo"),
        ("options", "{ maxBytes: number; defaults?: RuntimeDefaults }"),
    ];
    let output = &[
        (
            "info",
            "Pick<ResolvedModelInfo, 'defaultMaxTokens' | 'maxOutputTokens'>",
        ),
        ("defaults", "RuntimeDefaults"),
        ("contextWindow", "number | undefined"),
    ];
    let call = &[
        ("config", "CallConfig"),
        ("info", "ResolvedModelInfo"),
        ("defaults = {}", "RuntimeDefaults"),
    ];
    let resolved = "{ readonly config: CallConfig; readonly context: ModelContext | undefined; \
                    readonly inputModalities: readonly ModelModality[] | undefined }";
    let replay = &[
        ("options", "GenerateOptions"),
        ("adapter", "ModelAdapter"),
        ("registeredAdapter", "(provider: string) => ModelAdapter | undefined"),
    ];
    surfaces(
        module,
        vec![
            metadata("validateCatalogModels", catalog, "ModelInfo[]", "catalog"),
            metadata(
                "validateModelCatalogSnapshot",
                snapshot,
                "ModelCatalogSnapshot",
                "snapshot",
            ),
            Surface::new("normalizeResolvedModelInfo", normalize, "ResolvedModelInfo", "")
                .bridge("", "captureModel")
                .operation("")
                .layout(&[Slot::Params, Slot::Hooks], None)
                .flat(),
            metadata("defaultOutputTokens", output, "number | undefined", "defaultOutput"),
            Surface::new("resolveCallWithModelInfo", call, resolved, "")
                .bridge("", "captureCall")
                .operation("")
                .layout(&[Slot::Params, Slot::Hooks], None)
                .flat(),
            metadata("projectReplayForAdapter", replay, "GenerateOptions", "replay"),
        ],
    );
}

pub(super) fn compaction_summary(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentTask")],
        "../../internal/rust-host/agent-task.ts",
    );
    link(module, false, &[Value("createUserMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("BlockAssembler"), Type("TokenUsage")],
        "../../stream/index.ts",
    );
    link(
        module,
        false,
        &[Value("normalizeToolPairing")],
        "../history/normalize.ts",
    );
    link(
        module,
        false,
        &[Value("compactionAccounting")],
        "./accounting-binding.ts",
    );
    link(
        module,
        false,
        &[Value("COMPACTION_INSTRUCTION"), Value("compactionContentHooks")],
        "./compaction-content.ts",
    );
    link(
        module,
        false,
        &[Value("createReplayCharacterBudget")],
        "./summary-replay-windows.ts",
    );
    verbatim(
        module,
        "export type CompactionSummary = { summary: string; provider: string; model: string; usage?: TokenUsage }",
    );
    comment(module, &["Host values the Rust compaction summary task reads."], 0);
    module.line(
        "export const compactionSummaryHooks = { agentTask, createUserMessage, BlockAssembler, normalizeToolPairing, \
                 compactionAccounting, COMPACTION_INSTRUCTION, compactionContentHooks, createReplayCharacterBudget }",
    );
}
