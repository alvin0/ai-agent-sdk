import { effectReceipt } from "./run-effect-binding.ts"
import { hostError, sessionDiagnostics, summaryTimer } from "./session-bindings.ts"
import { retainSummaryReplay } from "./encoded-run-history.ts"
import { modelBatchSize } from "./run-model-stages.ts"
import type { CompactionPort } from "./run-ports.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import { errorCodeOf } from "../../errors/thrown-value.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import type { RuntimeCompactionOutcome, RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import type { AgentInvocationOptions } from "../../agent/session-contract.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { modelCompactionBudget } from "../../agent/memory/compaction-budget.ts"
import type { ToolSchema } from "../../contract/index.ts"
import type { ModelCallReport, ModelInvocationContext } from "../../observation/report.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { ReasoningEffortId } from "../../primitives/brand.ts"
import { runStamp } from "./run-engine-model.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runSpanId, runTraceId } from "./run-entropy.ts"
import { runModelCursor } from "./run-model-cursor.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { waitForSettlement } from "../../async/index.ts"
import { ModelError } from "../../errors/model-error.ts"
import { observationReceipts, type ProviderScope, type SequenceReceipt, type runObservationEffects } from "./run-observation-effects.ts"
import { estimateUsage } from "./run-usage-estimator.ts"

export type CompactionTrigger = "manual" | "pressure" | "context-overflow"

export type { CompactionPort } from "./run-ports.ts"

export interface CompactionEffects {
  context(): ModelInvocationContext | undefined
  observer: ReturnType<typeof runObservationEffects> | undefined
  openScope(scope: ProviderScope): void
  finishScope(): SequenceReceipt | undefined
}
function host() {
  return {
    retain() { throw new Error(sessionDiagnostics().hookReplacement) },
    hostError, sessionDiagnostics, summaryTimer, retainSummaryReplay, LifecycleHookStop, performLifecycleWave,
    errorCodeOf, snapshotUnsettledModelCall, modelCompactionBudget, deepFreeze, ReasoningEffortId,
    runStamp, runAbortScope, runSpanId, runTraceId, runModelCursor, waitForSettlement, ModelError,
    observationReceipts, estimateUsage,
    submit: (engine: CompactionPort, packet: object) => JSON.parse(engine.commitCompaction(JSON.stringify(packet))),
    select(engine: CompactionPort, packet: object) {
      const selected = engine.selectCompaction(JSON.stringify(packet))
      return JSON.parse(selected)
    },
    copy: (input: object) => ({ ...input }),
    envelope: (config: object, messages: object, options: object) => ({ ...config, messages, ...options }),
    failure: ({ message, ...fields }: { message: string }) => Object.assign(new Error(message), fields),
    timer: (lifetime: AbortController, timer: ReturnType<typeof summaryTimer>) =>
      setTimeout(() => lifetime.abort(new Error(timer.message)), timer.duration),
    clear: (timer: ReturnType<typeof setTimeout>) => clearTimeout(timer),
    iterator: (handle: AsyncIterable<unknown>) => handle[Symbol.asyncIterator](),
    pull: (signal: AbortSignal, cursor: ReturnType<typeof runModelCursor>) =>
      applyEffects(signal, [modelBatchSize], max => cursor.pull(max, false, () => {}), results => results?.[0]),
  }
}
export function performCompaction(
  owner: AgentSession,
  engine: CompactionPort,
  invocation: AgentInvocationOptions,
  inputPolicy: AgentCompactionConfig,
  parent: AbortSignal,
  delivery: {
    trigger: CompactionTrigger
    lifecycle?: AdmissionCallbacks | undefined
    runId?: string | undefined
    notify?: ((events?: AgentRunEvent[]) => void) | undefined
    context?: ModelInvocationContext | undefined
    additionalInstructions?: string | undefined
    tools: readonly ToolSchema[]
    summaryReport?: (report: ModelCallReport) => void
    effects?: CompactionEffects
  },
): Promise<CompactionResult | null> {
  return effectReceipt("compact", host(), owner, engine, invocation, inputPolicy, parent, delivery, false)
}
export function performRuntimeCompaction(
  owner: AgentSession,
  engine: CompactionPort,
  invocation: AgentInvocationOptions,
  inputPolicy: AgentCompactionConfig | false,
  tools: readonly ToolSchema[],
  invocationContext: { lifecycle?: AdmissionCallbacks | undefined; signal: AbortSignal; configuration?: RuntimeSessionConfiguration },
): Promise<RuntimeCompactionOutcome> {
  return effectReceipt("compact", host(), owner, engine, invocation, inputPolicy, tools, invocationContext, true)
}
