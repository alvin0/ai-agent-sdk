import { bindModelReceipts } from "./run-model-receipts.ts"
import { performWire } from "./host-executor.ts"
import { runUserInputEffect } from "./run-user-input-effect.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { admitLifecycle, type HookContext } from "./run-callbacks.ts"
import { toolRegistrations } from "./run-registrations.ts"
import { performMemoryStore } from "./run-memory-store-effect.ts"
import { effectReceipt, methodBinder } from "./run-effect-binding.ts"
import { resolveProgramContexts } from "./run-program-contexts.ts"
import { completeBatch, ReadStamp } from "./run-session-receipts.ts"
import type { Publication, SessionReceipt } from "./run-commands.ts"
import { Reactions } from "./run-effect-driver.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { reviewEffects } from "./run-tool-after.ts"
import { estimatorPorts, type UsageEstimation, type UsageReceipt } from "./run-usage-estimator.ts"
import { programState } from "./run-program-host.ts"
import { captured as immutableTools } from "../../agent/tool/callback-binding.ts"
import { programToolFacts } from "./run-program-capabilities.ts"
import { workStamp } from "./run-work-clock.ts"
import { runPipelineTimer } from "./run-pipeline-timer.ts"
import { invokeTimedHook } from "./run-hook-timing.ts"
import { bindDispatch, type Attach, type Choose } from "./run-model-dispatch.ts"
import { bindRead, type ReadPort } from "./run-model-io.ts"
import { runStamp } from "./run-engine-model.ts"
import type { Effect, Completion } from "./run-protocol.ts"
import type { EffectLease } from "./run-leases.ts"
import { effectPorts, type EffectOptions } from "./run-effect-ports.ts"
export { toolRegistrations, toolPolicyRegistrations } from "./run-registrations.ts"
export { runStamp } from "./run-engine-model.ts"
export type { Effect, Completion } from "./run-protocol.ts"
export type { HookContext } from "./run-callbacks.ts"

import type { CorrelationContext } from "../../observation/context.ts"

type Model = EffectLease["model"]

type Perform = (effect: Effect, context?: HookContext) => Completion | Promise<Completion>
type ModelHost = Record<"accounting" | "native" | "report" | "policy" | "observer" | "checked", true | undefined>
type Resume = <T>(effects: readonly Effect[], apply: (completions: Completion[] | undefined) => T | Promise<T>,
  context?: HookContext) => T | Promise<T>

interface RunState extends Model, Pick<EffectLease, "observer"> {
  abortedBeforeModelDispatch: boolean
  /** What the callbacks did behind an abort: one threw, the hooks behind one started, or the body in this slot
   * still runs. `abandoned` is the error of a nested call that ignored the end of its program. */
  marks: { threw: boolean; reached: boolean; deafSlot: number | undefined; abandoned: unknown }
  issueCapability: Perform
  errors: unknown[]
  runSignal: AbortSignal
  perform: Perform & { wave?: RunState["performWave"]; linger?: RunState["linger"] }
  linger: (effects: readonly Effect[], replies?: readonly unknown[]) => Promise<unknown> | undefined
  performWave: (effects: readonly Effect[], context?: HookContext) => (Completion | Promise<Completion>)[]
  bindRunLogger: (correlation: CorrelationContext) => void
  warnHooks: (failures: readonly object[]) => void
  estimateUsage: (input: UsageEstimation) => UsageReceipt | Promise<UsageReceipt>
  resume: Resume
  direct: RunCapabilities | undefined
  projectProgramTools: (slots: readonly number[]) => void
  retireToolTimers: (slots?: readonly number[]) => void
  markModelDispatchAbort: (effects: readonly Effect[]) => boolean
  interruptedModel: (stamp: ReturnType<typeof runStamp>) => ReturnType<Model["interrupted"]>
  closeRun: () => Promise<void>
}

function effectView(state: RunState, modelHost: ModelHost | undefined, stamp: () => ReturnType<typeof workStamp>,
  publicationScope: (tags: string) => "retain" | "sequence" | "model", read: boolean) {
  const { errors, reports, perform, runSignal: signal, observer, bindRunLogger, beginObservationScope,
    takeObservationReceipt, estimateUsage, resume, projectProgramTools, retireToolTimers,
    markModelDispatchAbort, interruptedModel, warnHooks, closeRun: close } = state
  Object.assign(perform, { wave: state.performWave, linger: state.linger })
  Object.assign(state.issueCapability, { linger: state.linger })
  const scopes = new Map<string, ReturnType<typeof publicationScope>>()
  const port = { errors, reports, perform, signal, observer, bindRunLogger, modelHost, stamp,
    attachRead(consume?: import("./http-effects.ts").ConsumeBody) {
      if (read && consume && !state.direct?.lifecycle) {
        Object.assign(state, { body: consume })
        const idle = new ReadStamp()
        port.readStamp = () => idle
      }
    },
    reactions: new Reactions<Effect, Completion, SessionReceipt, Publication>(),
    readStamp: stamp,
    publicationScope(tags: string) {
      const existing = scopes.get(tags)
      if (existing) return existing
      const lease = publicationScope(tags)
      if (scopes.size < 16) scopes.set(tags, lease)
      return lease
    },
    beginObservationScope, takeObservationReceipt, estimateUsage, resume,
    takeBackground: () => state.direct?.lifecycle?.drain(),
    projectProgramTools, retireToolTimers, markModelDispatchAbort, interruptedModel, warnHooks, close,
    marks: state.marks,
    get issueCapability() { return state.issueCapability },
    get abortedBeforeModelDispatch() { return state.abortedBeforeModelDispatch },
    get reaction() { return state.direct?.listen?.handoff?.snapshot() },
    get modelReport() { return state.report },
    get modelTiming() { return state.timing },
    get accountingStop() { return state.accountingStop },
  }
  return Object.defineProperty(port, "complete", whole) as typeof port & { complete: typeof completeBatch }
}
const whole = { value: completeBatch }

interface OpenRun extends Pick<EffectLease, "request" | "direct"> {
  signal: AbortSignal | undefined
  record: unknown
  context: object | undefined
  logContext: object | undefined
}
const given = (value: unknown) => value !== undefined

/** What the capabilities and the request of a run ask for, one bit each. Rust plans the ports of the run with them. */
function runFacts({ direct, record, request, signal }: OpenRun) {
  const { observation, logger, exactStreamLimit, publishEvents, workTime, hasNativeTools, requiresReport, usagePolicy,
    programHost }: Partial<RunCapabilities> = direct ?? {}
  const facts = [given(direct), given(record), given(observation), given(logger), exactStreamLimit === true,
    publishEvents === true, Boolean(workTime), Boolean(hasNativeTools), Boolean(requiresReport), given(usagePolicy),
    [request.maxTokens, request.imagePolicy, request.documentPolicy].some(given), given(signal), given(programHost)]
  return facts.reduce((bits, fact, index) => bits | Number(fact) << index, 0)
}

type ReadBoundary = { until?: string; initial?: number }
function reads(batch: { size: number; ahead: string; index: number }, boundary?: string | ReadBoundary) {
  const ahead = batch.ahead.split(" ")
  if (typeof boundary !== "object" || !boundary.until) return { size: batch.size, index: batch.index, ahead }
  const until = boundary.until
  const delayed = [...ahead, until]
  let opening = true
  let first = false
  return {
    size: batch.size, index: batch.index,
    get initial() {
      first = opening
      opening = false
      return first ? boundary.initial : undefined
    },
    // If step-start already reached the consumer, allow the initial read-ahead.
    get ahead() { return first && !boundary.until ? delayed : ahead },
    get until() { return first ? boundary.until : until },
  }
}

function packetListener(run: BoundRun) {
  const listen = run.direct?.listen
  if (run.pullProgress && listen?.handoff) return { listen, signal: run.runSignal }
  return undefined
}

/** Rust decides how much one pull takes and if the run owns the context of its model calls. The context of its logs
 * follows. */
function openRun(run: BoundRun, own: boolean,
  batch: number | { size: number; ahead: string; index: number }, progress: number | false) {
  const { context, direct } = run
  const boundary = (direct as { firstBoundary?: string | ReadBoundary } | undefined)?.firstBoundary
  run.pullBatch = typeof batch === "number" ? batch : batch.size
  if (typeof batch !== "number") run.pullWindow = reads(batch, boundary)
  run.pullProgress = progress
  bindModelReceipts(run)
  bindRead(run, packetListener(run))
  if (!direct) return
  if (direct.listen?.handoff && run.signal) direct.listen.handoff.signal = run.signal
  if (own) {
    const { agentId, runId, traceId, parentSpanId: spanId, conversationId, conversationId: sessionId } = direct
    run.context = { ...context, agentId, correlation: { runId, traceId, spanId, conversationId, sessionId },
      terminalCheckpointOwner: "agent-run" }
  }
  run.logContext = { runId: direct.runId, conversationId: direct.conversationId }
}

// The ports hold no run data, so all runs share them. The first run makes them.
const openPorts = () => ({
  ...effectPorts(), methodBinder, performWire, admitLifecycle,
  toolContext: (run: object, call: object) => ({ ...run, ...call }),
  deleteTools(target: { tools?: unknown }) { delete target.tools },
  appendTool: (captured: { tools: Iterable<ToolDefinition> }, tool: ToolDefinition) => [...captured.tools, tool],
  toolRegistrations, performMemoryStore, resolveProgramContexts,
  deepFreeze, messageOf, ToolError, runUserInputEffect, reviewEffects, estimatorPorts, programState, immutableTools,
  programToolFacts, runPipelineTimer, invokeTimedHook,
})
let ports: ReturnType<typeof openPorts> | undefined

type BoundRun = RunState & OpenRun & ReadPort & import("./run-effect-ports.ts").OpenRun
type Check = (tokens: unknown, window: unknown, image: unknown, document: unknown) => boolean
type Issue = Parameters<ReturnType<typeof effectPorts>["openTools"]>[2]
type Plan = {
  programs: boolean
  ownContext: boolean
  bindLogger: boolean
  measure: boolean
  observe: boolean
  batch: number
  ahead: string | null
  progress: number | null
  model: Omit<Record<keyof ModelHost, boolean>, "checked"> | null
}

type Binding = [string, Issue, Parameters<typeof effectView>[3], Check | undefined, Choose, Attach]

function modelHost(request: OpenRun["request"], model: Plan["model"], check?: Check): ModelHost | undefined {
  if (!model) return
  const { accounting, native, report, policy, observer } = model
  // A logger can replace limits before the check. Delay this second read until after opening all ports.
  const checked = check?.(request.maxTokens, request.contextWindow, request.imagePolicy, request.documentPolicy)
  return { accounting: accounting || undefined, native: native || undefined, report: report || undefined,
    policy: policy || undefined, observer: observer || undefined, checked: checked || undefined }
}

function bindLog(run: BoundRun, plan: Plan) {
  run.bindRunLogger = correlation => {
    const logger = run.direct?.logger?.(correlation)
    if (logger === undefined || run.logContext === undefined) return
    run.logContext = { ...run.logContext, logger }
    if (plan.ownContext) run.context = { ...run.context, logger }
  }
  run.warnHooks = failures => {
    const logger = run.logContext?.logger
    if (logger === undefined) return
    for (const failure of failures) logger.warn("Lifecycle hook failed", failure as Parameters<typeof logger.warn>[1])
  }
  if (!plan.bindLogger) return
  const { traceId, parentSpanId: spanId, runId, conversationId, conversationId: sessionId } = run.direct!
  run.bindRunLogger({ traceId, spanId, parentSpanId: null, runId, conversationId, sessionId })
}

function openEffects(value: OpenRun, ports: ReturnType<typeof effectPorts>) {
  const [data, issue, classify, check, choose, cursor] = effectReceipt<Binding>("bindEffects", value, runFacts(value))
  const plan = JSON.parse(data) as Plan
  const run = value as BoundRun
  if (plan.measure) run.work = ports.runWorkClock()
  if (plan.observe) run.observer = ports.runObservationEffects(run.direct!.observation!)
  const batch = plan.ahead === null ? plan.batch : { size: plan.batch, ahead: plan.ahead, index: 0 }
  openRun(run, plan.ownContext, batch, plan.progress ?? false)
  bindDispatch(run, choose, cursor)
  bindLog(run, plan)
  ports.openTools(run, plan.programs, issue)
  const stamp = plan.measure ? run.work!.sample : runStamp
  return effectView(run, modelHost(run.request, plan.model, check), stamp, classify, !plan.measure)
}

export function runEffects(
  registry: EffectLease["registry"], request: EffectLease["request"],
  initialTools: readonly ToolDefinition[], ...[context, record, direct, first]: EffectOptions
) {
  const { signal } = request
  // JS owns the live ports for one run. Keep the shape stable across releases.
  const run = {
    registry, request, initialTools, host: ports ??= openPorts(), context, record, direct, first,
    signal, runSignal: signal, tools: initialTools, errors: [], reports: [],
    openedModel: false, hasEntered: false, abortedBeforeModelDispatch: false,
    marks: { threw: false, reached: false, deafSlot: undefined, abandoned: undefined },
    logContext: undefined, model: undefined as unknown,
    work: undefined, observer: undefined, observed: undefined, fault: undefined, leases: undefined,
    timers: undefined, retireTimer: undefined, forget: undefined, capabilities: undefined, issueCapability: undefined,
    pullBatch: undefined, pullWindow: undefined, pullProgress: undefined, body: undefined,
    stream: undefined, report: undefined,
    timing: undefined, accountingStop: undefined, policy: undefined,
  }
  run.model = run
  return openEffects(run, run.host)
}
