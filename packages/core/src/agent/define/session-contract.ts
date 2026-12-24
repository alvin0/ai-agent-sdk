// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { ExperimentalCodeModeScope } from '../tool/code-mode.ts'
import type { ExperimentalProgramGrant } from '../tool/nested.ts'
import type { ApprovalBroker } from '../tool/approval.ts'
import type { ToolDefinition } from '../tool/definition.ts'
import type { ToolInterceptor } from '../tool/pipeline-contract.ts'
import type { SpillStore, ToolOutputOverflowPolicy } from '../tool/output-budget.ts'
import type { ContextSection } from '../context/types.ts'
import { type ToolCatalog } from '../tool/registry.ts'
import { History, type HistoryLimits, type HistorySnapshot } from '../history/history.ts'
import type { TurnHooks } from '../loop/types.ts'
import { type AgentCompactionOptions } from '../memory/compaction-config.ts'
import { AgentMemory, type AgentMemorySnapshot } from '../memory/memory.ts'
import { type AgentRunEvent, type AgentRunOutcome } from '../mode/run-agent.ts'
import type { UserInputBroker } from '../mode/user-input.ts'
import type { Message, UserMessage } from '../../message/index.ts'
import type { ModelRegistry } from '../../runtime/index.ts'
import type { ObservationPort, ObservationResource } from '../../observation/index.ts'
import type { SpanId, TraceId } from '../trace/trace.ts'
import type { RunLedgerLimits, UsagePolicy } from '../accounting/report.ts'
import type { RunReport } from '../accounting/delivery-types.ts'
import type { ImageRetentionOptions } from '../history/image-retention.ts'
import type { ToolErrorRendering } from '../tool/errors.ts'
import type { SkillDiagnosticObserver } from '../skill/catalog-diagnostics.ts'
import { type SkillResourceBase, type SkillSource } from '../skill/index.ts'
import type { AgentSession } from './session.ts'
import type { JsonValue } from '../../primitives/index.ts'

export type AgentInput = string | UserMessage

/**
 * Deployment-neutral resource guards for normal model/tool turns in one session.
 *
 * Count, loop and total-time limits are opt-in: omitted or 'auto' never stops a turn, so a long run is
 * not cut short and its spent tokens are not wasted. Set a number to enforce one. Loop guards still
 * steer the model with periodic warnings; a model call is still cut when its stream goes silent for
 * `modelIdleTimeoutMs`.
 */
export interface AgentRuntimeLimits {
  readonly teardownTimeoutMs?: number;
  /** Opt-in total model-call deadline; none by default. */
  readonly modelTimeoutMs?: number | 'auto';
  /** Longest silence between model stream chunks before the call is cut; defaults to 10 minutes. */
  readonly modelIdleTimeoutMs?: number;
  readonly maxModelRequestBytes?: number;
  readonly maxModelResponseBytes?: number;
  readonly maxModelStreamEvents?: number;
  readonly maxToolResultBytes?: number;
  /** Opt-in per-call tool deadline (a tool's own timeoutMs still applies); none by default. */
  readonly maxToolDurationMs?: number | 'auto';
  readonly toolTeardownTimeoutMs?: number;
  readonly maxParallelToolCalls?: number;
  /** Opt-in hard stop after this many consecutive failed tool calls; none by default. */
  readonly maxConsecutiveToolErrors?: number | 'auto';
  /** Warn the model after every this-many consecutive failed tool calls; defaults to 4. */
  readonly consecutiveToolErrorWarningAt?: number;
  /** Warn the model after every this-many identical tool calls; defaults to 3. */
  readonly repeatToolWarningAt?: number;
  /** Opt-in hard stop for identical tool calls; none by default. */
  readonly repeatToolLimit?: number | 'auto';
  /** Warn the model after every this-many repetitions of a tool-call cycle; defaults to 2. */
  readonly toolCycleWarningAt?: number;
  /** Opt-in hard stop for repeated tool-call cycles; none by default. */
  readonly toolCycleLimit?: number | 'auto';
  readonly maxToolCycleLength?: number;
  /**
   * Estimated tokens of text one tool result may put in front of the model;
   * defaults to 10,000.
   */
  readonly maxToolResultTokens?: number;
  /**
   * What happens to a result over that budget; defaults to `auto`.
   *
   * `auto` spills when a spill store is mounted on the session and truncates
   * when none is. `truncate` never needs a store; `spill` falls back to
   * truncating rather than losing the result.
   */
  readonly toolResultOverflow?: ToolOutputOverflowPolicy;
  /**
   * What a spent tool-call budget does to the turn; defaults to
   * `force-final-answer`.
   *
   * `continue` turns the budget into a notice rather than a wall, leaving the
   * turn bounded by steps, tokens, and the run-level ledger. Long research and
   * team leads want it: for them the useful call is usually the last one.
   * Step/loop-guard exhaustion allows one tools-disabled final report, subject
   * to token/run limits and cancellation.
   */
  readonly onExhausted?: 'force-final-answer' | 'stop' | 'continue';
  /**
   * Default 'auto': no aggregate token ceiling. A number sets a hard stop for
   * normal rounds (including retries/finalizers), excluding compaction.
   * Summary calls use compaction limits; run reports still include their usage.
   * Mandatory usage policy applies to every call in the invocation.
   */
  readonly maxTotalTokens?: number | 'auto';
  /** Token headroom for one tools-disabled final report; ignored with auto total tokens. Default zero. */
  readonly finalReportReserveTokens?: number;
  /** Exempt-only steps to confirm an answer a budget forced; deep mode defaults to 2, basic to 0. */
  readonly finalizeSteps?: number;
  /**
   * Opt-in limit on how long `request_user_input` waits for an answer. Falls back to a numeric
   * `maxToolDurationMs`; with neither set, the run waits until the person answers or it is cancelled.
   */
  readonly userInputTimeoutMs?: number;
  /**
   * Wall-clock budget for one turn's work, excluding waits for a person. When
   * it passes the turn answers from the evidence it has (reason
   * `budget-exhausted` / `time`) instead of being cancelled. Default 'auto'.
   */
  readonly maxTurnDurationMs?: number | 'auto';
  /** Opt-in per-hook deadline; none by default. */
  readonly hookTimeoutMs?: number | 'auto';
  readonly hookTeardownTimeoutMs?: number;
  /** Maximum settlement time for each host memory-store load or commit callback. */
  readonly memoryOperationTimeoutMs?: number;
  /** Maximum time granted to each invocation event observer. Defaults to 30 seconds. */
  readonly observerTimeoutMs?: number;
}

export interface AgentRunEventBufferLimits {
  readonly maxEvents?: number;
  readonly maxBytes?: number;
}

export interface AgentSessionOptions {
  readonly experimentalCodeMode?: false | ExperimentalCodeModeScope;
  readonly registry: ModelRegistry;
  /** Stable application-facing id; generated automatically when omitted. */
  readonly conversationId?: string;
  /** Resume an existing history; otherwise the session starts empty. */
  readonly history?: History;
  /** In-memory append-only history resource limits. */
  readonly historyLimits?: HistoryLimits;
  /** Bound image blocks sent to the model; optional persistence removes old image bytes from snapshots. */
  readonly imageRetention?: ImageRetentionOptions;
  /** How tool failures are rendered to the model. Defaults to `[CODE] message`; false preserves legacy text. */
  readonly toolErrorRendering?: ToolErrorRendering;
  /** Skip invalid provider candidates by default; true restores all-or-nothing discovery. */
  readonly strictSkillCandidates?: boolean;
  /** Receives bounded diagnostics for skill candidates that discovery skips. */
  readonly onSkillDiagnostic?: SkillDiagnosticObserver;
  /** Per-session model/tool resource guards; safe defaults apply when omitted. */
  readonly runtimeLimits?: AgentRuntimeLimits;
  /** Application tools added to the tools declared by the agent. */
  readonly tools?: ToolCatalog | readonly ToolDefinition<any>[];
  /** Per-session sources, filtered by the definition's skillIds when declared. */
  readonly skills?: readonly SkillSource[];
  /** Workspace selector forwarded to cwd-sensitive skill providers. */
  readonly skillCwd?: string;
  readonly userInput?: UserInputBroker;
  readonly approvals?: ApprovalBroker;
  /**
   * Where oversized tool output is saved instead of being cut.
   *
   * Mounting one switches the `auto` overflow policy from truncating to
   * spilling, and registers the `read_tool_output` tool so the model can read
   * back what was taken out of its context.
   */
  readonly spillStore?: SpillStore;
  /**
   * Experimental: program tools and the tools each may call. Off by default.
   * Child calls spend this turn's tool budget and never enter model history.
   */
  readonly experimentalPrograms?: readonly ExperimentalProgramGrant[];
  readonly interceptors?: readonly ToolInterceptor[];
  /**
   * Model-visible context recomputed before every model round.
   *
   * Each section owns one surface node and rewrites it only when its content
   * changes. Sections perform no I/O of their own here: a filesystem-backed
   * section is built by a platform package and mounted through this option.
   */
  readonly contextSections?: readonly ContextSection[];
  readonly hooks?: TurnHooks;
  readonly onEvent?: (event: AgentRunEvent) => void | Promise<void>;
  readonly lifecycleHooks?: import('../../internal/rust-host/agent-hook-registry.ts').LifecycleHooksConfig;
  /** Pluggable delivery backend for canonical run/model/tool observations. */
  readonly observation?: ObservationPort;
  /** Deployment metadata attached to every canonical observation event. */
  readonly observationResource?: ObservationResource;
  /** Missing provider-usage behavior; defaults to a warning with unknown totals. */
  readonly usagePolicy?: UsagePolicy;
  /** Hard resource limits for the in-memory canonical run ledger. */
  readonly ledgerLimits?: RunLedgerLimits;
  /** Hard resource limits for public run events waiting on a consumer. */
  readonly eventBufferLimits?: AgentRunEventBufferLimits;
  /** Resume explicit task memory; otherwise definition seeds are used. */
  readonly memory?: AgentMemory | AgentMemorySnapshot;
  /** Override the definition's compaction policy for this conversation. */
  readonly compaction?: AgentCompactionOptions | false;
  readonly trace?: {
    readonly traceId?: TraceId;
    readonly parentSpanId?: SpanId;
  };
  /** Join one shared local/remote agent team and optionally expose its model tools. */
  readonly team?: AgentTeamMemberOptions;
}

export interface AgentSessionTeamPort {
  /** Runtime-owned invocation lifetime, including consumer cancellation. */
  observeInvocation?(sender: string, signal: AbortSignal): void;
  attach(session: AgentSession, options?: AgentSessionTeamAttachmentOptions): void;
  toolsFor(sender: string, access?: 'full' | 'reporting'): readonly ToolDefinition<any>[];
  instructionsFor(name: string): string;
  /** Optional live projection, applied after runtime tools are composed. */
  filterCatalog?(sender: string, catalog: ToolCatalog): ToolCatalog;
}

export interface AgentSessionTeamAttachmentOptions {
  readonly name?: string;
  readonly description?: string;
  readonly instructions?: string;
  readonly role?: 'lead' | 'peer';
  readonly agentType?: string;
  /** @internal Initial managed-worker assignment. */
  readonly lifecycleTask?: string;
  /**
   * `false` attaches no team tools; `'reporting'` withholds the blocking verbs
   * (`wait_agents`, `followup_task`), which is what an agent created for one
   * bounded task needs in order to have a stopping point.
   *
   * Spelled out rather than imported as `TeamToolAccess`: definition/session
   * ownership must not point back out at the team control plane, and the
   * repository's agent-boundary check enforces that.
   */
  readonly tools?: boolean | 'full' | 'reporting';
}

/** Attach a session to one shared local/remote agent control plane. */
export interface AgentTeamMemberOptions extends AgentSessionTeamAttachmentOptions {
  readonly team: AgentSessionTeamPort;
}

/** One JSON-safe envelope containing everything needed to resume a conversation. */
export interface AgentSessionSnapshot {
  readonly version: 1;
  readonly conversationId: string;
  readonly agentId: string;
  readonly history: HistorySnapshot;
  readonly memory: AgentMemorySnapshot;
  /** Optional in v1 so snapshots written before skill support remain valid. */
  readonly skills?: {
    /** Bodies/resources are never persisted here; current providers rehydrate them lazily. */
    readonly activated: readonly AgentSessionActivatedSkillSnapshot[];
  };
}

export interface AgentSessionActivatedSkillSnapshot {
  readonly id: string;
  readonly provider: string;
  readonly source: string;
  readonly catalogRevision?: string;
  readonly locator?: JsonValue;
  /** Prevent a resumed session from silently switching scoped resource bundles. */
  readonly resourceBase?: SkillResourceBase;
}

/** Runtime dependencies used when opening a persisted conversation. */
export interface AgentResumeSessionOptions extends Omit<AgentSessionOptions, 'conversationId' | 'history' | 'memory'> {
  readonly snapshot: AgentSessionSnapshot;
}

export interface AgentInvocationOptions {
  /**
   * Model for THIS run only; the session binding is untouched and the next run
   * without an override returns to it.
   *
   * Resolved and validated before the run acquires anything, and frozen for the
   * duration of that run: every step of one turn reaches the same model, so a
   * mid-turn tool result is never answered by a model that did not see the
   * request that produced it. Switching model drops an inherited effort and
   * output ceiling — see `sessionCallConfig`.
   */
  readonly model?: {
    readonly provider: string;
    readonly model: string;
  };
  /** Output ceiling for this run only. */
  readonly maxTokens?: number;
  readonly outputFormat?: import('../../contract/index.ts').ModelOutputFormat;
  readonly validateOutput?: (value: unknown) => void;
  /** strict rejects text-only models with images; project permits lossy conversion. */
  readonly imagePolicy?: 'strict' | 'project';
  /** strict rejects document-incompatible models; project permits lossy conversion. */
  readonly documentPolicy?: 'strict' | 'project';
  readonly signal?: AbortSignal;
  /** Observe events when using run()/runPending(); stream() already exposes them directly. */
  readonly onEvent?: (event: AgentRunEvent) => void | Promise<void>;
}

export interface AgentResponse {
  readonly text: string;
  readonly outcome: AgentRunOutcome;
  readonly report: RunReport;
  readonly message?: Message;
}

/** Eager single-consumer event stream with independently awaitable terminal artifacts. */
export interface AgentRunHandle extends AsyncIterable<AgentRunEvent> {
  readonly runId: string;
  readonly result: Promise<AgentResponse>;
  readonly report: Promise<RunReport>;
}
