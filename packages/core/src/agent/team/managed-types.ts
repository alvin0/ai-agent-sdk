// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { MemoryBinding } from '../memory/persistence-types.ts'
import type { TeamProgressOptions } from './team-progress.ts'
import type { JsonValue } from '../../primitives/index.ts'
import type { ManagedTeamCollaborationOptions } from '../../contract/collaboration-types.ts'
import type { ModelRegistry } from '../../runtime/index.ts'
import type { AgentRunEvent } from '../mode/run-agent.ts'
import type { DefinedAgent } from '../define/definition.ts'
import type { AgentSession, AgentSessionOptions } from '../define/session.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import type { ToolCatalog } from '../tool/registry.ts'
import type { AgentTeam } from './team.ts'
import type { AgentTeamOptions } from './types.ts'

type DetachedSessionOptions = Omit<AgentSessionOptions, 'registry' | 'team' | 'tools'>

type WorkerSessionOptions = DetachedSessionOptions & {
  readonly tools?: ToolCatalog | readonly ToolDefinition<any>[];
}

type ScopedWorkerSessionOptions = {
  readonly [Key in keyof WorkerSessionOptions]: WorkerSessionOptions[Key] | undefined
}

/** `fresh` starts from the task; `fork` copies the lead's completed conversation. */
export type ManagedAgentSpawnContext = 'fresh' | 'fork'

/** How freely the lead should delegate. This is guidance, not an authorization boundary. */
export type ManagedAgentDelegationMode = 'explicit' | 'proactive'

export interface ManagedBoardChannel {
  readonly name: string;
  /** Allow only these absolute member paths to read. Omit for all members. */
  readonly read?: readonly string[];
  /** Readers allowed to start threads. Omit for all readers. */
  readonly post?: readonly string[];
  /** Readers allowed to reply. Omit for all readers. */
  readonly reply?: readonly string[];
}

export interface ManagedMessageBoardOptions {
  readonly channels: readonly ManagedBoardChannel[];
  /** Optional team-scoped CAS store. Board and team memory keys are isolated. */
  readonly binding?: MemoryBinding;
}

export interface ManagedMemoryNote {
  readonly kind: 'objective' | 'constraint' | 'decision' | 'fact' | 'progress' | 'next-step';
  readonly text: string;
  readonly id?: string;
}

export interface ManagedMemoryEntry {
  readonly id: string;
  readonly kind: 'objective' | 'constraint' | 'decision' | 'fact' | 'progress' | 'next-step';
  readonly text: string;
  readonly author: string;
  readonly pinned: boolean;
  readonly createdAt: string;
  readonly updatedAt: string;
}

export interface ManagedTeamMemoryOptions {
  readonly seed?: readonly ManagedMemoryNote[];
  readonly maxItems?: number;
  readonly maxItemChars?: number;
  readonly maxStoredChars?: number;
  readonly maxInjectedChars?: number;
  /** Use a team scope and stable team id for shared persistence. */
  readonly binding?: MemoryBinding;
}

/** Optional host-defined worker roles, including opt-in SDK presets. */
export interface ManagedAgentRole {
  /** Off withholds team records and both memory tools. */
  readonly memory?: 'on' | 'off';
  /** Referred to by `spawn_agent`; the enum the lead chooses from. */
  readonly name: string;
  /** What this role is for. Shown to the lead in the spawn tool schema. */
  readonly description: string;
  /** When choosing it is correct — and when it is premature. */
  readonly whenToUse?: string;
  /** Added to the worker's own instructions; defaults to `description`. */
  readonly instructions?: string;
  /**
   * Host-tool names to retain from the worker's available tools. Never grants new tools.
   * A restricted role disables native tools, skills and `experimentalPrograms`, and caps team tools at reporting.
   * A definition with `experimentalCodeMode` keeps code mode when the role lists the code tool name.
   */
  readonly tools?: readonly string[];
  /** Force a context mode, e.g. fresh for an independent review. */
  readonly context?: ManagedAgentSpawnContext;
}

/** What to do about two workers that would write the same files at once. */
export type WriteScopeConflictPolicy = 'reject' | 'warn' | 'off'

export interface ManagedAgentSpawnRequest {
  /** With team memory enabled, choose instead of context. Memory skips lead history. */
  readonly fork?: 'all' | 'none' | 'memory';
  /** Optional stable team address; generated as worker_N when omitted. */
  readonly name?: string;
  readonly task: string;
  /** Short specialization added to the generated worker's instructions. */
  readonly specialty?: string;
  /**
   * Context the worker starts from; defaults to
   * {@link ManagedAgentTeamOptions.defaultSpawnContext}.
   */
  readonly context?: ManagedAgentSpawnContext;
  /** One of {@link ManagedAgentTeamOptions.roles}, when the host declared any. */
  readonly role?: string;
  /** Registered producers that must settle before dispatch; failures also release dependents. */
  readonly dependsOn?: readonly string[];
  /** Workspace-relative scheduling declarations, not filesystem authorization. */
  readonly writes?: readonly string[];
}

export interface ResolvedManagedAgentSpawnRequest extends ManagedAgentSpawnRequest {
  readonly name: string;
  readonly context: ManagedAgentSpawnContext;
  readonly dependsOn: readonly string[];
  readonly writes: readonly string[];
}

export interface ManagedAgentWorkerResult {
  readonly worker: string;
  readonly agentId: string;
  readonly conversationId: string;
  readonly text: string;
  readonly structured?: JsonValue;
  readonly succeeded: boolean;
}

/**
 * Where a generated worker is in its life.
 *
 * Finished workers remain addressable, but automatically release concurrency slots.
 */
export type ManagedAgentWorkerStatus = 'pending' | 'running' | 'completed' | 'failed' | 'closed'

export interface ManagedAgentWorker {
  readonly name: string;
  readonly agentId: string;
  readonly conversationId: string;
  readonly task: string;
  readonly specialty?: string;
  /** Context this worker was started from. */
  readonly context: ManagedAgentSpawnContext;
  readonly role?: string;
  /** Workers that had to settle before this one could start. */
  readonly dependsOn: readonly string[];
  /** Files this worker declared it would write. */
  readonly writes: readonly string[];
  readonly status: ManagedAgentWorkerStatus;
  /** Non-fatal problems with the division of work, e.g. an accepted overlap. */
  readonly warnings?: readonly string[];
  readonly result?: ManagedAgentWorkerResult;
  readonly error?: string;
}

export interface ManagedAgentTeamOptions {
  /** Enable managed channel and thread tools independently of task collaboration. */
  readonly messageBoard?: ManagedMessageBoardOptions;
  /** Enable a bounded, shared memory distinct from member session memory. */
  readonly memory?: ManagedTeamMemoryOptions;
  readonly lifecycleHooks?: AgentSessionOptions['lifecycleHooks'];
  readonly registry: ModelRegistry;
  readonly lead: DefinedAgent;
  readonly leadName?: string;
  readonly leadDescription?: string;
  readonly team?: AgentTeam | AgentTeamOptions;
  readonly maxWorkers?: number;
  /** Runtime-owned user progress; enabled by default with bounded fail-safe scheduling. */
  readonly progressUpdates?: false | TeamProgressOptions;
  /** FIFO batch backlog; queued items hold no worker slot. Defaults to 2 * maxWorkers; zero disables it. */
  readonly maxQueued?: number;
  /** Lean model tools by default; legacy preserves earlier tool names and schemas. */
  readonly modelToolSurface?: 'lean' | 'legacy';
  /**
   * Plain lean leads expose only spawn_agent until a successful spawn. Default true.
   * False restores the previous eager schemas/descriptions and full lead guidance.
   * Existing members or successful spawn history also reveal controls.
   * Legacy and collaboration always expose their full catalog.
   */
  readonly progressiveToolDisclosure?: boolean;
  /** Bounded accepted model follow-ups. Defaults to 64. */
  readonly maxPendingInputs?: number;
  /** Opt-in shared task board and bounded peer wakes. */
  readonly collaboration?: boolean | ManagedTeamCollaborationOptions;
  /** Defaults to proactive. Explicit delegates only when the user or host instructions ask for delegation. */
  readonly delegationMode?: ManagedAgentDelegationMode;
  /** Host-supplied nesting depth of this lead, starting at zero. Defaults to zero. */
  readonly depth?: number;
  /**
   * Maximum delegation depth. Defaults to one (lead plus workers); zero disables spawning.
   * Hosts composing nested teams must pass the child depth. Opaque host tools remain host-owned.
   */
  readonly maxDepth?: number;
  /**
   * Inherit application tools only for generated workers without explicit tools/template/factory. Default true.
   * False also clears cloned lead code mode, nativeTools, skills and skillIds. Explicit worker grants remain available.
   * Guarded lead tools require the same interceptors, approval broker and tool lifecycle gates on the worker.
   */
  readonly inheritLeadTools?: boolean;
  /**
   * Host tool names that must not be inherited (e.g. deploy, commit). Team/control and user-input tools
   * are always excluded from inheritance, including tools marked awaitsPerson. Default empty.
   */
  readonly leadOnlyTools?: readonly string[];
  /**
   * Automatically hold/continue the lead for pending work and wake it for reports.
   * Defaults to true for this convenience helper. Set false for host-driven turns;
   * reports remain delivered quietly and all lifecycle APIs stay available.
   */
  readonly autoLeadCoordination?: boolean;
  /** Team tools exposed to workers; defaults to reporting. Full also enables peer coordination. */
  readonly workerTeamTools?: false | 'reporting' | 'full';
  /** Treat a clean completion with empty text as failure. Defaults to false (tool-only work is valid). */
  readonly requireWorkerText?: boolean;
  /** Maximum UTF-8 worker task bytes. Defaults to 64 KiB. */
  readonly maxTaskBytes?: number;
  /** Maximum UTF-8 specialty bytes. Defaults to 8 KiB. */
  readonly maxSpecialtyBytes?: number;
  /**
   * Context a `spawn_agent` call starts a worker from when it does not say.
   * Defaults to `'fresh'`.
   *
   * `'fresh'` is the default because forking is not free: the worker pays for
   * the lead's whole conversation in input tokens on every round it runs, and
   * a worker whose task genuinely stands alone gains nothing for it. A host
   * that knows its workers always operate on the lead's workspace — and so
   * would otherwise watch each of them rediscover it — should set `'fork'`
   * here rather than hope the lead remembers to ask.
   */
  readonly defaultSpawnContext?: ManagedAgentSpawnContext;
  /**
   * Worker kinds the lead may choose from, with what each is for.
   *
   * Declaring them replaces free-text `specialty` with an enum, and puts each
   * role's `whenToUse` in the spawn schema — the one place the lead is certain
   * to read before choosing. Leave it unset and `specialty` behaves as before.
   */
  readonly roles?: readonly ManagedAgentRole[];
  /**
   * What to do when a spawn declares `writes` overlapping a worker that would
   * run at the same time. Defaults to `'reject'`.
   *
   * Rejecting is the default because the alternative is silent data loss: both
   * workers write the file and the later write wins. The refusal names the
   * conflicting worker and the overlap, so the lead's available fix — add it
   * to `dependsOn`, or narrow the scope — is visible in the error itself.
   * `'warn'` records it on the worker instead and lets it run; `'off'` skips
   * the check.
   */
  readonly writeScopePolicy?: WriteScopeConflictPolicy;
  /**
   * Cap on how much of a dependency's result is handed to its dependents.
   * Defaults to 8 KiB per dependency; at least 4 bytes. Full results remain readable by scoped tool.
   */
  readonly maxDependencyReportBytes?: number;
  /**
   * Settled workers retained for follow-ups and result paging. Above this bound, accepting a spawn removes
   * the oldest idle workers whose current result the lead already received; their results stay readable
   * from the closed-member archive. Host-driven workers whose results the lead never took are kept.
   * Defaults to 256.
   */
  readonly maxRetainedWorkers?: number;
  /** Opt-in active run deadline, excluding queued dependencies and setup. None by default. */
  readonly workerTimeoutMs?: number;
  /** Maximum wait per worker event observer callback. Defaults to 1 second. */
  readonly observerTimeoutMs?: number;
  /**
   * How long closing one worker waits for it to stop.
   * Defaults to {@link DEFAULT_WORKER_CLOSE_TIMEOUT_MS}.
   *
   * After that its slot is freed regardless. A worker that ignores its
   * cancellation must not be able to hold the harness at its cap forever.
   */
  readonly closeTimeoutMs?: number;
  /**
   * Allow model-invoked close_agent to cancel unfinished work (default true).
   * Host closeWorker, disposal and user cancellation are always available.
   */
  readonly allowModelWorkerCancellation?: boolean;
  /**
   * Opt-in limit on how long `spawn_agent` may take to get a worker running. None by default.
   *
   * Only the setup: the worker's own deadline is `workerTimeoutMs`, and how
   * long the lead may WAIT for it is the team's `waitTimeoutMs` — pass it
   * through `team: { waitTimeoutMs }` when building the harness.
   */
  readonly spawnTimeoutMs?: number;
  /** Defaults to cloning the lead definition under the generated worker id. */
  readonly workerTemplate?: DefinedAgent;
  readonly workerFactory?: (request: ResolvedManagedAgentSpawnRequest) => DefinedAgent | Promise<DefinedAgent>;
  readonly leadSessionOptions?: DetachedSessionOptions & {
    readonly tools?: ToolCatalog | readonly ToolDefinition<any>[];
  };
  /**
   * Generated workers inherit eligible lead definition and session host tools by default.
   * Supplying tools replaces that application toolset (including definition tools); [] opts out.
   * Templates/factories use only their own tools when no override is supplied. Team tools are configured separately.
   */
  readonly workerSessionOptions?: WorkerSessionOptions;
  /**
   * Per-worker runtime dependencies for least-privilege tools and workspace policy.
   * Only defined values override workerSessionOptions; undefined preserves the base option.
   */
  readonly workerSessionOptionsFactory?: (request: ResolvedManagedAgentSpawnRequest) => ScopedWorkerSessionOptions | Promise<ScopedWorkerSessionOptions>;
  /** Observe every generated worker's model, tool, trace, and compaction events. */
  readonly onWorkerEvent?: (worker: string, event: AgentRunEvent) => void | Promise<void>;
}

export interface WorkerRuntime {
  readonly request: ResolvedManagedAgentSpawnRequest;
  readonly session: AgentSession;
  /** Exact commissioned workers, independent of address reuse or roster removal. */
  dependencies: readonly WorkerRuntime[];
  starting: boolean;
  settledComplete: boolean;
  closeTask: Promise<ManagedAgentWorkerStatus> | undefined;
  status: ManagedAgentWorkerStatus;
  /**
   * Whether the lead's own turn created this worker.
   *
   * It decides who is owed the completion report. A worker the MODEL spawned
   * belongs to a conversation that is waiting for a synthesis, so its report
   * wakes an idle lead. A worker the HOST spawned belongs to the host, which is
   * driving the lead itself; waking it there would start a turn the caller did
   * not ask for.
   */
  readonly leadDriven: boolean;
  /**
   * Cancels this worker's run.
   *
   * Owned here rather than by the team: `AgentTeam.cancel` only aborts a
   * team-scheduled wake, not a run a host started itself, so without this a
   * detached worker would survive both `close_agent` and `dispose`.
   */
  readonly controller: AbortController;
  /**
   * Set the moment a close begins, before anything is aborted.
   *
   * `status` cannot carry this: it only becomes `'closed'` after the run has
   * settled, so the abort's own rejection arrives while the worker still looks
   * like a running one — and gets reported to the lead as a FAILURE it did not
   * cause and cannot act on.
   */
  closing: boolean;
  /**
   * This worker's own deadline, so a run that ended can say WHY.
   *
   * An expired deadline surfaces as an ordinary abort — indistinguishable from
   * a close, or from a cancelled parent — unless the signal that expired is
   * kept and asked. Codex reports a status the parent can branch on; this is
   * what makes one reportable here.
   */
  deadline: AbortSignal | undefined;
  /** Resolves when the run has ended and been recorded. Never rejects. */
  settled: Promise<void>;
  /**
   * Releases a worker held back by `dependsOn`; undefined once it has started.
   *
   * The team holds the matching promise, so `wait_agents` and `list_agents`
   * report a held worker as `pending` rather than as one that has finished.
   */
  start: (() => void) | undefined;
  /** Resolves {@link settled}; called exactly once, whatever ended the worker. */
  markSettled: () => void;
  /** A redirected held task retains its producer identity until replacement settles. */
  inputOwnsSettlement?: boolean;
  warnings: readonly string[];
  result: ManagedAgentWorkerResult | undefined;
  error: string | undefined;
  readonly evidence: {
    status: ManagedAgentWorkerStatus;
    result: ManagedAgentWorkerResult | undefined;
    error: string | undefined;
  };
}
