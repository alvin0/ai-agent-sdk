//! Team helper facades: worker outcomes, shared team helpers, validation, retention, result
//! claims, spawn observation, board notices and tools, the lead session and the team observation
//! view. Each forwards to the Rust `teamHelpers` glue with lazily read host hooks.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, declared_class, glue_class, hooks, surfaces};
use super::codex_surface::{comment, hook_factory, verbatim};

#[path = "../../../rust/core/src/team/surface_model/batch_limits.rs"]
mod batch_limits;

const ACTION_PARAMS: &[Slot] = &[Slot::Action, Slot::Params];
const ACTION_THIS_PARAMS: &[Slot] = &[Slot::Action, Slot::Raw("this"), Slot::Params];

/// `agentGlue('teamHelpers', [action, ...params], hooks())`.
fn team(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("teamHelpers")
        .layout(ACTION_PARAMS, Some("hooks()"))
}

/// A class member passing `this` after the action.
fn member(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    team(name, params, result, action)
        .layout(ACTION_THIS_PARAMS, Some("hooks()"))
        .method()
}

fn glue(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
}

fn agent_policy(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
}

pub(super) fn managed_outcomes(module: &mut Module) {
    agent_policy(module);
    link(module, false, &[Type("AgentResponse")], "../define/session.ts");
    link(
        module,
        false,
        &[Type("ManagedAgentWorkerStatus"), Type("WorkerRuntime")],
        "./managed-types.ts",
    );
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    glue(module);
    link(module, true, &[Value("asJson"), Value("errorMessage")], "./common.ts");
    verbatim(
        module,
        "/** Worker states that will never change again on their own. */
export const SETTLED_WORKER_STATUS: ReadonlySet<ManagedAgentWorkerStatus> =
  new Set<ManagedAgentWorkerStatus>(['completed', 'failed', 'closed'])

export const WORKER_STATE = { active: 1, settled: 2, pending: 4 } as const",
    );
    hook_factory(module, &["agentPolicy", "requireTeamRuntime"]);
    let status = &[("status", "ManagedAgentWorkerStatus")];
    surfaces(module, vec![
        team("managedWorkerStatusCode", status, "number", "outcome.statusCode"),
        team("managedWorkerState", status, "number", "outcome.state"),
        team("workerIsSettled", status, "boolean", "outcome.settled"),
        team("failureOf", &[("response", "AgentResponse"), ("requireText", "boolean")], "string | undefined", "outcome.failure")
            .docs(&["Why a worker's run did not produce an answer, or undefined when it actually answered."]),
        team("recordEvidence", &[("runtime", "WorkerRuntime")], "void", "outcome.evidence")
            .docs(&["Detached evidence keeps full reports available without retaining producer sessions or ancestor chains."]),
    ]);
}

pub(super) fn common(module: &mut Module) {
    link(
        module,
        false,
        &[Value("validateTeamObject"), Value("validateTeamText")],
        "./validation-bridge.ts",
    );
    link(module, false, &[Value("systemRandomId")], "../../platform/adapter.ts");
    link(module, false, &[Type("ContentBlock")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("deepFreeze as freezeDeep"), Type("JsonValue")],
        "../../primitives/index.ts",
    );
    agent_policy(module);
    glue(module);
    verbatim(
        module,
        "export const deepFreeze = <T>(value: T): T => freezeDeep(value)",
    );
    link(
        module,
        true,
        &[Value("parseMessageTool"), Value("parseWaitTool")],
        "../../internal/rust-host/team-arguments.ts",
    );
    link(
        module,
        true,
        &[Value("abortable"), Value("combineSignals"), Value("withTimeout")],
        "../../internal/rust-host/team-signals.ts",
    );
    verbatim(
        module,
        "export { systemRandomId as newTeamId, systemRandomId as newMessageId }
export const DEFAULT_MIN_WAIT_TIMEOUT_MS = 10_000
export const TEAM_TOOL_NAMES = Object.freeze({
  list: 'list_agents', result: 'get_agent_result', send: 'send_message', followup: 'followup_task', wait: 'wait_agents',
} as const)
export { validateTeamObject as object, validateTeamText as nonEmpty, validateTeamText as boundedString }
export const asJson = (value: unknown): JsonValue => value as JsonValue",
    );
    hook_factory(module, &["agentPolicy", "deepFreeze: freezeDeep"]);
    let ms = &[("ms", "number | undefined")];
    let label = ("label", "string");
    surfaces(
        module,
        vec![
            team(
                "messageToolSchema",
                &[("description", "string")],
                "Record<string, unknown>",
                "common.messageSchema",
            ),
            team("byteLength", &[("value", "unknown")], "number", "common.byteLength"),
            team("deepCloneFreeze", &[("value", "T")], "T", "common.cloneFreeze").generic(),
            team(
                "errorMessage",
                &[("error", "unknown")],
                "string",
                "outcome.errorMessage",
            ),
            team(
                "optionalDeadline",
                ms,
                "AbortSignal | undefined",
                "common.optionalDeadline",
            ),
            team("deadlineOrNever", ms, "AbortSignal", "common.deadlineOrNever"),
            team("memberName", &[("value", "unknown")], "string", "common.memberName"),
            team(
                "positiveInteger",
                &[("value", "number"), label],
                "number",
                "validate.positive",
            ),
            team(
                "emptyObject",
                &[("raw", "unknown"), label],
                "Record<string, never>",
                "common.emptyObject",
            ),
            team(
                "messageContent",
                &[("value", "string | readonly ContentBlock[]"), ("maxBytes", "number")],
                "readonly ContentBlock[]",
                "common.messageContent",
            ),
        ],
    );
}

pub(super) fn validation_bridge(module: &mut Module) {
    agent_policy(module);
    glue(module);
    hook_factory(module, &["agentPolicy"]);
    let label = ("label", "string");
    let limits = [("limit?", "number"), ("local?", "boolean")];
    surfaces(
        module,
        vec![
            team(
                "validateTeam",
                &[("kind", "string"), label, ("value", "unknown"), limits[0], limits[1]],
                "void",
                "validate.team",
            ),
            team(
                "validateTeamText",
                &[("value", "unknown"), label, limits[0], limits[1]],
                "string",
                "validate.text",
            ),
            team(
                "validateTeamObject",
                &[("value", "unknown"), label],
                "Record<string, unknown>",
                "validate.object",
            ),
        ],
    );
}

pub(super) fn managed_validation(module: &mut Module) {
    agent_policy(module);
    link(module, false, &[Type("ManagedAgentSpawnContext")], "./managed-types.ts");
    glue(module);
    link(
        module,
        true,
        &[Value("validateTeamObject as object")],
        "./validation-bridge.ts",
    );
    hook_factory(module, &["agentPolicy"]);
    let value = ("value", "unknown");
    let label = ("label", "string");
    surfaces(
        module,
        vec![
            team(
                "stringArray",
                &[value, label],
                "readonly string[]",
                "validate.stringArray",
            ),
            team(
                "spawnContext",
                &[value],
                "ManagedAgentSpawnContext",
                "validate.spawnContext",
            ),
            team("memberName", &[value], "string", "validate.memberName"),
            team("nonEmpty", &[value, label], "string", "validate.text"),
            team(
                "boundedString",
                &[value, label, ("maxBytes", "number")],
                "string",
                "validate.text",
            )
            .extra(&["true"]),
            team(
                "positiveInteger",
                &[("value", "number"), label],
                "number",
                "validate.positive",
            ),
            team(
                "assertDependencyOffset",
                &[("text", "string"), ("offset", "number")],
                "void",
                "validate.offset",
            ),
        ],
    );
}

pub(super) fn team_result_claims(module: &mut Module) {
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    link(module, false, &[Type("AgentMemberOutcome")], "./types.ts");
    glue(module);
    verbatim(
        module,
        "interface ResultClaims {
  readonly recipients: { readonly size: number }
  readonly delivered: { readonly size: number }
  claim(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  isClaimed(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  release(recipient: string, worker: string, outcome: AgentMemberOutcome): boolean
  forgetRecipient(recipient: string): void
  forgetWorker(worker: string): void
  clear(): void
}",
    );
    hook_factory(module, &["requireTeamRuntime"]);
    team("createResultClaims", &[], "ResultClaims", "claims").emit(module);
}

pub(super) fn collaboration_notifications(module: &mut Module) {
    link(module, false, &[Value("createUserMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("runRustPolicy")],
        "../../internal/rust-host/policy.ts",
    );
    link(module, false, &[Type("TeamSessionPort")], "./contracts.ts");
    link(module, false, &[Type("AgentTeam")], "./team.ts");
    link(
        module,
        false,
        &[Type("CollaborationBoardSnapshot")],
        "../../contract/collaboration-types.ts",
    );
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    glue(module);
    hook_factory(module, &["createUserMessage", "runRustPolicy", "requireTeamRuntime"]);
    let board = ("board", "CollaborationBoardSnapshot");
    let init = &[
        ("team", "AgentTeam"),
        ("lead", "string"),
        ("sessions", "ReadonlyMap<string, TeamSessionPort>"),
        ("onWake", "() => void"),
    ];
    glue_class(
        module,
        "CollaborationNotifications",
        vec![
            member("constructor", init, "void", "notices.init").constructor(),
            member(
                "changed",
                &[
                    ("before", "CollaborationBoardSnapshot"),
                    ("after", "CollaborationBoardSnapshot"),
                ],
                "void",
                "notices.changed",
            ),
            member("memberClosed", &[("name", "string"), board], "void", "notices.closed"),
        ],
    );
}

pub(super) fn collaboration_tools(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../tool/definition.ts",
    );
    agent_policy(module);
    link(
        module,
        false,
        &[Type("CollaborationTaskBoard")],
        "./collaboration-board.ts",
    );
    glue(module);
    hook_factory(module, &["agentPolicy", "defineTool"]);
    let params = &[
        ("board", "CollaborationTaskBoard"),
        ("sender", "string"),
        ("lead", "string"),
    ];
    team(
        "collaborationBoardTools",
        params,
        "readonly ToolDefinition<any>[]",
        "boardTools",
    )
    .emit(module);
}

pub(super) fn team_observation(module: &mut Module) {
    link(module, false, &[Type("ObservationPort")], "../../observation/index.ts");
    link(module, false, &[Type("TurnHooks")], "../loop/event-types.ts");
    link(module, false, &[Type("RunUsageReport")], "../accounting/report.ts");
    link(
        module,
        false,
        &[Type("AgentTeamMember"), Type("AgentMemberOutcome")],
        "./types.ts",
    );
    let timeline = [
        Type("TeamSnapshot"),
        Type("TeamTimelineData"),
        Type("TeamTimelineEvent"),
        Type("TeamWakeReason"),
    ];
    link(module, false, &timeline, "./team-timeline.ts");
    link(
        module,
        false,
        &[Value("connectObservation")],
        "./rust-observation-host.ts",
    );
    link(module, false, &[Value("deepCloneFreeze")], "./common.ts");
    glue(module);
    verbatim(
        module,
        "/** @internal Session instrumentation is runtime-owned. */
export interface TeamObservedSessionOptions {
  readonly observation?: ObservationPort
  readonly hooks?: TurnHooks
}
export interface TeamSettlementUsage {
  readonly runId: string
  readonly usage: RunUsageReport
}",
    );
    hook_factory(module, &["connectObservation", "deepCloneFreeze"]);
    let init = &[
        ("id", "string"),
        ("emit", "(event: TeamTimelineEvent) => void"),
        ("listening = () => true", "() => boolean"),
        (
            "ancestry = {}",
            "{ readonly parentTeamId?: string; readonly depth?: number }",
        ),
        ("team?", "object"),
    ];
    let name = ("member", "string");
    glue_class(
        module,
        "TeamObservation",
        vec![
            member("constructor", init, "void", "observation.init").constructor(),
            member(
                "childContext",
                &[],
                "{ parentTeamId: string; depth: number }",
                "observation.child",
            )
            .getter(),
            member(
                "bindProgress",
                &[("team", "object")],
                "void",
                "observation.bindProgress",
            ),
            member("record", &[("data", "TeamTimelineData")], "void", "observation.record"),
            member("attach", &[("member", "AgentTeamMember")], "void", "observation.attach"),
            member("input", &[name], "void", "observation.input"),
            member(
                "accepted",
                &[name, ("sender", "string")],
                "void",
                "observation.accepted",
            ),
            member(
                "wake",
                &[name, ("reason", "TeamWakeReason"), ("sender?", "string")],
                "void",
                "observation.wake",
            ),
            member(
                "outcome",
                &[
                    name,
                    ("outcome", "AgentMemberOutcome"),
                    ("report?", "TeamSettlementUsage"),
                ],
                "void",
                "observation.outcome",
            ),
            member(
                "snapshot",
                &[("members", "readonly AgentTeamMember[]")],
                "TeamSnapshot",
                "observation.snapshot",
            ),
            member("clear", &[], "void", "observation.clear"),
            member(
                "sessionOptions",
                &[name, ("options", "T")],
                "T",
                "observation.sessionOptions",
            )
            .generic_bound("TeamObservedSessionOptions"),
        ],
    );
}

pub(super) fn collaboration_board(module: &mut Module) {
    link(
        module,
        false,
        &[Value("abortable"), Value("combineSignals"), Value("deepFreeze")],
        "./common.ts",
    );
    let board = [
        Value("boardChange"),
        Value("boardCommand"),
        Value("boardCallbacks"),
        Value("configureBoard"),
        Type("TeamBoardBinding"),
    ];
    link(module, false, &board, "../../internal/rust-host/team-board.ts");
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    link(module, false, &[Type("TeamTimelineData")], "./team-timeline.ts");
    let types = [
        Type("CollaborationBoardSnapshot"),
        Type("CollaborationTask"),
        Type("CollaborationTaskView"),
        Type("CreateCollaborationTask"),
        Type("ManagedTeamCollaborationOptions"),
        Type("UpdateCollaborationTask"),
    ];
    link(module, false, &types, "../../contract/collaboration-types.ts");
    glue(module);
    verbatim(module, "interface BoardHost {
  readonly lead: string
  readonly signal: AbortSignal
  assertMember(name: string): void
  beforeChange?(actor: string, action: string, task: CollaborationTask, signal: AbortSignal): Promise<void> | undefined
  changed(before: CollaborationBoardSnapshot, after: CollaborationBoardSnapshot, actor: string,
    change: { operation: Extract<TeamTimelineData, { kind: 'board-operation' }>['operation']; task: CollaborationTask }): void
}");
    hook_factory(
        module,
        &[
            "requireTeamRuntime",
            "deepFreeze",
            "configureBoard",
            "boardCommand",
            "boardChange",
            "boardCallbacks",
            "combineSignals",
            "abortable",
        ],
    );
    let init = &[("options", "ManagedTeamCollaborationOptions"), ("host", "BoardHost")];
    let filter = ("filter?", "{ ids?: string[]; status?: string; compact?: boolean }");
    let create = &[
        ("actor", "string"),
        ("input", "CreateCollaborationTask"),
        ("signal?", "AbortSignal"),
    ];
    let update = &[
        ("actor", "string"),
        ("input", "UpdateCollaborationTask"),
        ("signal?", "AbortSignal"),
    ];
    let change = |name, params, action| member(name, params, "Promise<CollaborationTaskView>", action);
    let fields = [
        "private readonly host: BoardHost",
        "private readonly state: TeamBoardBinding",
        "private snapshotValue: CollaborationBoardSnapshot",
        "private tail: Promise<unknown>",
    ];
    declared_class(
        module,
        "CollaborationTaskBoard",
        &fields,
        vec![
            member("constructor", init, "void", "board.init").constructor(),
            member("snapshot", &[], "CollaborationBoardSnapshot", "board.snapshot"),
            member("list", &[filter], "readonly CollaborationTaskView[]", "board.list")
                .overloads(&["list(): readonly CollaborationTaskView[]"]),
            change("create", create, "board.create"),
            change("update", update, "board.update"),
        ],
    );
}

pub(super) fn managed_spawn_queue(module: &mut Module) {
    agent_policy(module);
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    link(
        module,
        false,
        &[Type("ManagedSpawnOrder")],
        "../../internal/rust-runtime/managed-team.ts",
    );
    glue(module);
    hook_factory(module, &["agentPolicy", "requireTeamRuntime"]);
    comment(
        module,
        &["A FIFO backlog with no worker/session allocation and exactly-once cancellation."],
        0,
    );
    let init = &[("signal", "AbortSignal"), ("free", "() => number")];
    let enqueue = &[
        ("prepared", "T"),
        ("signal", "AbortSignal"),
        ("start", "() => Promise<unknown>"),
        ("cancelled", "() => void"),
    ];
    let fields = [
        "private readonly signal: AbortSignal",
        "private readonly free: () => number",
        "private readonly entries: Map<number, { prepared: T; start(): Promise<unknown> }>",
        "private readonly order: ManagedSpawnOrder",
    ];
    declared_class(
        module,
        "ManagedSpawnQueue<T extends { queued: boolean; controller: AbortController }>",
        &fields,
        vec![
            member("constructor", init, "void", "queue.init").constructor(),
            member("size", &[], "number", "queue.size").getter(),
            member("drain", &[], "void", "queue.drain"),
            member("enqueue", enqueue, "void", "queue.enqueue"),
        ],
    );
}

pub(super) fn managed_tool_input(module: &mut Module) {
    link(module, false, &[Type("ToolDefinition")], "../tool/definition.ts");
    link(
        module,
        false,
        &[Value("ToolRegistry"), Type("ToolCatalog")],
        "../tool/registry.ts",
    );
    link(module, false, &[Type("ManagedAgentSpawnRequest")], "./managed-types.ts");
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    link(module, false, &[Value("toolDefinitions")], "./managed-capabilities.ts");
    glue(module);
    hook_factory(
        module,
        &["ToolRegistry", "toolDefinitions", "policy: teamSurfacePolicy"],
    );
    let supplied = ("supplied", "ToolCatalog | readonly ToolDefinition<any>[] | undefined");
    let parse = |name, kind, result| {
        team(name, &[("value", "unknown")], result, "input.parse")
            .layout(&[Slot::Action, Slot::Raw(kind), Slot::Params], Some("hooks()"))
    };
    surfaces(
        module,
        vec![
            team(
                "mergeTools",
                &[supplied, ("generated", "readonly ToolDefinition<any>[]")],
                "ToolRegistry",
                "input.merge",
            ),
            parse("parseCloseTool", "'close'", "{ name: string; cancelRunning: boolean }"),
            parse("parseSpawnTool", "'spawn'", "ManagedAgentSpawnRequest"),
            team(
                "parseSurfaceArgs",
                &[("kind", "string"), ("raw", "unknown")],
                "T",
                "input.parse",
            )
            .generic(),
        ],
    );
}

pub(super) fn managed_batch_coverage(module: &mut Module) {
    link(
        module,
        false,
        &[Value("deferred")],
        "../../internal/rust-host/executor.ts",
    );
    link(module, false, &[Value("teamSurface")], "./rust-surface.ts");
    glue(module);
    verbatim(
        module,
        "export interface BatchCoverage {
  completed: number
  failed: string[]
  pending: string[]
  deficit: string[]
}
type ItemStatus = 'assigned' | 'queued' | 'running' | 'completed' | 'failed' | 'cancelled'",
    );
    hook_factory(module, &["teamSurface", "deferred"]);
    let fields = [
        "private readonly rust: ReturnType<typeof teamSurface>",
        "private readonly waiters: Map<string, ReturnType<typeof deferred<void>>>",
    ];
    let assign = &[
        ("names", "readonly string[]"),
        ("ids", "readonly (string | undefined)[]"),
    ];
    let update = &[("target", "string"), ("status", "ItemStatus"), ("usable?", "boolean")];
    declared_class(
        module,
        "ManagedBatchCoverage",
        &fields,
        vec![
            member("constructor", &[], "void", "coverage.init").constructor(),
            member("assign", assign, "void", "coverage.assign"),
            member("update", update, "void", "coverage.update"),
            member("wait", &[("target", "string")], "Promise<void>", "coverage.wait"),
            member("settled", &[], "Promise<void>", "coverage.settled"),
            member("view", &[], "BatchCoverage", "coverage.view"),
        ],
    );
}

pub(super) fn managed_capabilities(module: &mut Module) {
    link(module, false, &[Type("DefinedAgent")], "../define/definition.ts");
    link(module, false, &[Type("ToolRegistry")], "../tool/registry.ts");
    link(
        module,
        false,
        &[Type("ManagedAgentRole"), Type("ManagedAgentTeamOptions")],
        "./managed-types.ts",
    );
    link(
        module,
        false,
        &[Value("depthFacts"), Value("workerTools"), Value("selectDepth")],
        "./rust-capability-host.ts",
    );
    agent_policy(module);
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    link(
        module,
        true,
        &[
            Value("listTools as toolDefinitions"),
            Value("codeMode as inheritedCodeMode"),
        ],
        "./rust-capability-host.ts",
    );
    glue(module);
    verbatim(
        module,
        "type DepthOptions = Pick<ManagedAgentTeamOptions, 'depth' | 'maxDepth'>",
    );
    hook_factory(
        module,
        &[
            "depthFacts",
            "workerTools",
            "selectDepth",
            "agentPolicy",
            "policy: teamSurfacePolicy",
        ],
    );
    let depth = ("options", "DepthOptions");
    let child = ("child?", "boolean");
    let role = ("role", "ManagedAgentRole | undefined");
    let worker = &[
        ("options", "ManagedAgentTeamOptions"),
        ("definition", "DefinedAgent"),
        ("supplied", "ManagedAgentTeamOptions['workerSessionOptions']"),
        role,
    ];
    surfaces(
        module,
        vec![
            team(
                "managedDepth",
                &[depth],
                "{ depth: number; maxDepth: number }",
                "caps.depth",
            ),
            team("atManagedDepthLimit", &[depth, child], "boolean", "caps.limit"),
            team(
                "filterToolsByDepth",
                &[("tools", "readonly T[]"), depth, child],
                "readonly T[]",
                "caps.filter",
            )
            .generic_bound("{ readonly name: string }"),
            team("managedWorkerTools", worker, "ToolRegistry", "caps.worker"),
            team(
                "assertWorkerToolInheritance",
                &[("options", "ManagedAgentTeamOptions")],
                "void",
                "caps.assert",
            ),
            team(
                "managedWorkerInstructions",
                &[("name", "string"), role],
                "string",
                "caps.prompt",
            ),
        ],
    );
}

pub(super) fn team_instructions(module: &mut Module) {
    link(module, false, &[Type("TeamRoster")], "./team-roster.ts");
    link(module, false, &[Value("memberName")], "./common.ts");
    link(module, false, &[Value("routingGuidance")], "./team-support.ts");
    glue(module);
    hook_factory(module, &["memberName", "routingGuidance"]);
    let params = &[("id", "string"), ("roster", "TeamRoster"), ("name", "string")];
    team("teamInstructions", params, "string", "caps.instructions").emit(module);
}

pub(super) fn managed_batch_payload(module: &mut Module) {
    link(module, false, &[Type("BatchWorkerView")], "./managed-batch-spawn.ts");
    link(module, false, &[Value("modelResults")], "./team-results.ts");
    link(module, false, &[Type("BatchCoverage")], "./managed-batch-coverage.ts");
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    glue(module);
    verbatim(
        module,
        "type BatchResults = ReturnType<typeof modelResults>
type BatchFlags = { timed_out?: boolean; interrupted?: boolean; cancelled?: boolean; guidance?: string | undefined }",
    );
    hook_factory(module, &["modelResults", "policy: teamSurfacePolicy"]);
    module.line(&format!(
        "export const BATCH_PAYLOAD_BYTES = {}",
        batch_limits::BATCH_PAYLOAD_BYTES
    ));
    let payload = &[
        ("workers", "readonly BatchWorkerView[]"),
        ("coverage", "BatchCoverage"),
        ("results?", "BatchResults"),
        ("flags?", "BatchFlags"),
    ];
    let result = "{ workers: BatchWorkerView[]; coverage: BatchCoverage; results: BatchResults; omitted: string[]; guidance?: string }";
    let budget = &[
        ("targets", "readonly string[]"),
        ("ids", "readonly string[]"),
        ("guidance?", "string"),
    ];
    surfaces(
        module,
        vec![
            team("batchPayload", payload, result, "batch.payload"),
            team("assertBatchMetadataBudget", budget, "void", "batch.budget"),
        ],
    );
}

pub(super) fn managed_reports(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ManagedAgentWorker"), Type("WorkerRuntime")],
        "./managed-types.ts",
    );
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    glue(module);
    hook_factory(module, &["policy: teamSurfacePolicy"]);
    let workers = &[("workers", "readonly WorkerRuntime[]"), ("maxReportBytes", "number")];
    surfaces(
        module,
        vec![
            team(
                "managedDependencyReport",
                workers,
                "string | undefined",
                "reports.dependencies",
            ),
            team(
                "managedWorkerView",
                &[("runtime", "WorkerRuntime")],
                "ManagedAgentWorker",
                "reports.view",
            ),
        ],
    );
}

pub(super) fn team_lifecycle(module: &mut Module) {
    link(module, false, &[Type("AgentRunEvent")], "../mode/run-agent.ts");
    link(
        module,
        false,
        &[Type("AgentMemberOutcome"), Type("AgentTeamEvent")],
        "./types.ts",
    );
    link(module, false, &[Type("LocalMemberRuntime")], "./team-runtime-types.ts");
    link(module, false, &[Value("waitForSettlement")], "../../async/index.ts");
    glue(module);
    verbatim(
        module,
        "type ObserverHost = { roster: Pick<ReadonlyMap<string, LocalMemberRuntime>, 'get'>
  onAgentEvent: ((member: string, event: AgentRunEvent) => void | Promise<void>) | undefined
  observerTimeoutMs: number; emit(event: AgentTeamEvent): void }",
    );
    hook_factory(module, &["waitForSettlement"]);
    let member = ("member", "LocalMemberRuntime");
    let observe = &[
        ("host", "ObserverHost"),
        ("member", "string"),
        ("event", "AgentRunEvent"),
    ];
    surfaces(
        module,
        vec![
            team(
                "recordOutcome",
                &[member, ("outcome", "AgentMemberOutcome")],
                "void",
                "lifecycle.outcome",
            ),
            team(
                "markPending",
                &[member, ("until", "Promise<void> | undefined")],
                "void",
                "lifecycle.pending",
            ),
            team("observeAgentEvent", observe, "Promise<void>", "lifecycle.observe"),
        ],
    );
}

pub(super) fn managed_progress_tool(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../tool/definition.ts",
    );
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    link(module, false, &[Type("ManagedProgress")], "./managed-progress.ts");
    glue(module);
    verbatim(
        module,
        "export interface ProgressRequest { interval_ms?: number; targets?: string[]; stop?: boolean }",
    );
    hook_factory(module, &["defineTool", "policy: teamSurfacePolicy"]);
    surfaces(
        module,
        vec![
            team(
                "parseProgressRequest",
                &[("raw", "unknown")],
                "ProgressRequest",
                "progressTool.parse",
            ),
            team(
                "progressTool",
                &[("progress", "ManagedProgress")],
                "ToolDefinition<ProgressRequest>",
                "progressTool.tool",
            ),
        ],
    );
}

pub(super) fn managed_progress(module: &mut Module) {
    link(
        module,
        false,
        &[Type("TeamProgressOptions"), Type("TeamProgressStopReason")],
        "./team-progress.ts",
    );
    link(module, false, &[Type("ProgressRequest")], "./managed-progress-tool.ts");
    link(
        module,
        false,
        &[Value("connectProgress"), Type("ProgressHost")],
        "./rust-progress-host.ts",
    );
    glue(module);
    verbatim(module, "type Binding = ReturnType<typeof connectProgress>");
    hook_factory(module, &["connectProgress"]);
    let init = &[
        ("host", "ProgressHost"),
        ("options", "false | TeamProgressOptions | undefined"),
    ];
    let reason = ("reason", "TeamProgressStopReason");
    declared_class(
        module,
        "ManagedProgress",
        &["private readonly binding: Binding"],
        vec![
            member("constructor", init, "void", "bind.progress.init").constructor(),
            member("enabled", &[], "Binding['enabled']", "bind.progress.enabled").getter(),
            member(
                "beginManagedInvocation",
                &[("signal", "AbortSignal")],
                "ReturnType<Binding['begin']>",
                "bind.progress.begin",
            ),
            member(
                "finishInvocation",
                &[reason, ("owner?", "number | null")],
                "void",
                "bind.progress.finish",
            ),
            member("state", &[], "ReturnType<Binding['state']>", "bind.progress.state"),
            member(
                "configure",
                &[("request", "ProgressRequest")],
                "ReturnType<Binding['configure']>",
                "bind.progress.configure",
            ),
            member(
                "stop",
                &[("reason?", "TeamProgressStopReason")],
                "void",
                "bind.progress.stop",
            ),
            member("dispose", &[], "void", "bind.progress.dispose"),
        ],
    );
}

pub(super) fn team_tools(module: &mut Module) {
    link(
        module,
        false,
        &[Value("markValidatedControl")],
        "../tool/generated-control.ts",
    );
    link(module, false, &[Value("statusOnly")], "./team-results.ts");
    link(module, false, &[Value("resultTool")], "./team-result-tool.ts");
    link(module, false, &[Value("executeTeamWait")], "./team-wait-operation.ts");
    link(module, false, &[Type("TeamToolsHost")], "./team-tool-host.ts");
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../tool/definition.ts",
    );
    link(module, false, &[Type("TeamToolAccess")], "./contracts.ts");
    link(module, false, &[Value("waitToolSchema")], "./team-support.ts");
    let common = [
        Value("messageToolSchema"),
        Value("parseMessageTool"),
        Value("parseWaitTool"),
        Value("emptyObject"),
        Value("memberName"),
        Value("DEFAULT_MIN_WAIT_TIMEOUT_MS"),
    ];
    link(module, false, &common, "./common.ts");
    glue(module);
    // One stable hooks object: the Rust tool factory caches its templates per hooks identity.
    hooks(
        module,
        &[
            "markValidatedControl",
            "statusOnly",
            "resultTool",
            "executeTeamWait",
            "defineTool",
            "waitToolSchema",
            "messageToolSchema",
            "parseMessageTool",
            "parseWaitTool",
            "emptyObject",
            "memberName",
            "DEFAULT_MIN_WAIT_TIMEOUT_MS",
        ],
    );
    let member = |name, params, result, action| {
        team(name, params, result, action)
            .layout(ACTION_THIS_PARAMS, Some("hooks"))
            .method()
    };
    let tools = &[
        ("sender", "string"),
        ("access?", "TeamToolAccess"),
        ("whenIdle?", "(target: string, signal: AbortSignal) => Promise<void>"),
    ];
    declared_class(
        module,
        "TeamTools",
        &["private readonly host: TeamToolsHost"],
        vec![
            member("constructor", &[("host", "TeamToolsHost")], "void", "bind.tools.init").constructor(),
            member("toolsFor", tools, "readonly ToolDefinition<any>[]", "bind.tools.for"),
        ],
    );
}
