import type { ExperimentalProgramGrant } from '../../tool/nested.ts'
import type { CallConfig } from '../../../contract/index.ts'
import type { ModelOutputFormat, NativeToolSchema, ToolChoice } from '../../../contract/index.ts'
import { type Message } from '../../../message/index.ts'
import type { FinishReason, TokenUsage } from '../../../stream/index.ts'
import type { ToolCallId } from '../../../primitives/index.ts'
import type { ModelRegistry } from '../../../runtime/index.ts'
import type { ModelCallReport } from '../../../observation/index.ts'
import type { RunAccountingPort } from '../../accounting/contracts.ts'
import { History } from '../../history/history.ts'
import type { ApprovalBroker } from '../../tool/approval.ts'
import type { ToolInterceptor, ToolCallRequest } from '../../tool/pipeline.ts'
import type { ToolCatalog } from '../../tool/registry.ts'
import type { SpillStore } from '../../tool/output-budget.ts'
import type { ContextSection } from '../../context/types.ts'
import { type SpanId, type TraceId, type TraceRef } from '../../trace/trace.ts'
import type { AssistantContentTiming, TurnBounds, TurnEndReason, TurnHooks } from '../types.ts'
import type { SdkLogger } from '../../../logging/types.ts'
import type { ImageRetentionOptions } from '../../history/image-retention.ts'
import type { ToolErrorRendering } from '../../tool/errors.ts'

/** How a mode confirms an answer its budget forced; see `RunTurnOptions.finalize`. */
export interface TurnFinalize {
  /** The only tools that may run in the window, budget-exempt or not. */
  readonly tools: readonly string[]
  /**
   * The instruction that opens the window, given the forced answer; undefined
   * ends the turn on that answer as before.
   */
  prompt(forced: { readonly text: string; readonly reason: Extract<TurnEndReason,
    { kind: 'budget-exhausted' } | { kind: 'completed' }> }): Message | undefined
  /**
   * Whether the window confirmed an answer. Only then may text written in the
   * window replace the forced answer; a model that declines to confirm often
   * writes a short note about what is missing, which must not erase the
   * evidence-bearing answer it qualifies.
   */
  confirmed(): boolean
}

export interface RunTurnOptions {
  /** @internal Inspect late steering before capturing the model request. */
  readonly lifecycleScope?: import('../../hooks/registry.ts').LifecycleScope
  /**
   * Lets a mode confirm an answer the budget forced, for up to
   * `bounds.finalizeSteps` more steps in which only `tools` run. The turn still
   * ends with the budget reason that forced the answer, and keeps that answer
   * unless the window produced a new one. Without it the turn ends on the
   * forced answer.
   */
  readonly finalize?: TurnFinalize
  readonly validateOutput?: (value: unknown) => void
  /** strict rejects known text-only models when request history contains images; project permits lossy conversion. */
  readonly imagePolicy?: 'strict' | 'project'
  /** Provider-neutral image count cap applied after hooks, to every model request. */
  readonly imageRetention?: ImageRetentionOptions
  /** Defaults to exposing stable tool error codes as `[CODE] message`. */
  readonly toolErrorRendering?: ToolErrorRendering
  /** strict rejects document refusal; project permits lossy conversion. */
  readonly documentPolicy?: 'strict' | 'project'
  readonly registry: ModelRegistry
  readonly config: CallConfig
  readonly history: History
  readonly tools?: ToolCatalog
  /** Tools executed inside the provider response (web search, image generation). */
  readonly nativeTools?: readonly NativeToolSchema[]
  /** Optional provider-neutral selection constraint for host or native tools. */
  readonly toolChoice?: ToolChoice
  /** Visible response format applied only when the loop produces its final answer. */
  readonly outputFormat?: ModelOutputFormat
  readonly system?: string
  readonly interceptors?: readonly ToolInterceptor[]
  readonly approvals?: ApprovalBroker
  readonly bounds?: Partial<TurnBounds>
  readonly hooks?: TurnHooks
  readonly signal?: AbortSignal
  /** Runtime-bound correlation; optional for the preserved low-level runner. */
  readonly logger?: SdkLogger
  /** Maximum wait for an uncooperative producer after the event consumer stops. Defaults to 30s. */
  readonly teardownTimeoutMs?: number
  /** Total wall-clock allowance for one model stream, including adapter preparation. Defaults to 10m. */
  /** Total model-call cap; omitted or 'auto' (default) means none. */
  readonly modelTimeoutMs?: number | 'auto'
  /** Longest silence between model stream chunks before the call is cut; defaults to 10 minutes. */
  readonly modelIdleTimeoutMs?: number
  /** Maximum serialized request bytes passed to a model adapter. Defaults to 32 MiB. */
  readonly maxModelRequestBytes?: number
  /** Maximum serialized response bytes accepted from one model stream. Defaults to 32 MiB. */
  readonly maxModelResponseBytes?: number
  /** Maximum chunks accepted from one model stream. Defaults to 100,000. */
  readonly maxModelStreamEvents?: number
  /** Maximum wall time for one policy/lifecycle hook. Defaults to 10 minutes. */
  /** Per-hook deadline; omitted or 'auto' (default) means none. */
  readonly hookTimeoutMs?: number | 'auto'
  /** Maximum wait after a timed-out hook ignores cancellation. Defaults to 30 seconds. */
  readonly hookTeardownTimeoutMs?: number
  /** Ask the model for concise user-visible progress narration around tool use. */
  readonly commentary?: 'auto' | 'concise' | 'off'
  readonly trace?: {
    readonly traceId?: TraceId
    readonly parentSpanId?: SpanId
    readonly conversationId?: string
    readonly agentId?: string
    readonly agentName?: string
  }
  /** Internal canonical accounting surface supplied by AgentSession. */
  readonly accounting?: RunAccountingPort
  /**
   * Where oversized tool output is saved instead of being cut.
   *
   * Mounting one switches the default `auto` policy from truncating to
   * spilling, so nothing the model asked for is lost — it reads a preview and
   * retrieves the rest.
   */
  readonly spillStore?: SpillStore
  /**
   * Experimental: program tools and the tools each may call. Off by default.
   * Child calls spend this turn's tool budget and never enter model history.
   */
  readonly experimentalPrograms?: readonly ExperimentalProgramGrant[]
  /**
   * Model-visible context recomputed before every model round.
   *
   * Each section owns one surface node and rewrites it only when its revision
   * changes, so unchanged context costs nothing after the first write.
   */
  readonly contextSections?: readonly ContextSection[]
}

/** Internal request phase: structured process rounds defer the caller's final format. */
export type ModelRoundPhase = 'standard' | 'process' | 'final' | 'forced-final'

export interface RoundResult {
  readonly trace: TraceRef
  readonly message?: Message
  readonly finish: FinishReason
  readonly usage?: TokenUsage
  readonly report?: ModelCallReport
  readonly usageRequired?: boolean
  readonly usageUnavailable?: boolean
  readonly calls: readonly ToolCallRequest[]
  /**
   * Tool-call ids the provider repeated, which were dropped rather than run.
   *
   * Two calls cannot share one id — a result pairs to exactly one — so the
   * repeat goes and the first one stands. Reported so the model can be told
   * what happened instead of silently receiving one result for two calls.
   */
  readonly droppedDuplicateCalls?: readonly string[]
  readonly afterToolCallIds: readonly ToolCallId[]
  readonly timing: AssistantContentTiming
}
