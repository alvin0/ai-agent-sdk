import { bindHandleMethods } from "./bind-handle-methods.ts"
import { requireAgentRuntime } from "./agent-policy.ts"
import { hostError, type Diagnostic, sessionDiagnostics, summaryTimer } from "./session-bindings.ts"
import { retainSummaryReplay } from "./encoded-run-history.ts"
import { performWire, type WireAction, type WireReply } from "./host-executor.ts"
import { modelBatchSize } from "./run-model-stages.ts"
import type { CompactionPort } from "./run-ports.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { performLifecycleWave, type Wave } from "./run-lifecycle-wave.ts"
import { errorCodeOf } from "../../errors/thrown-value.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import type { LegacyRunReport } from "../../agent/accounting/report.ts"
import type { RuntimeCompactionOutcome, RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import type { AgentInvocationOptions } from "../../agent/session-contract.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { modelCompactionBudget } from "../../agent/memory/compaction-budget.ts"
import type { ToolSchema } from "../../contract/index.ts"
import type { Message } from "../../message/index.ts"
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
import { observationReceipts, type ObservationReply, type ObservationAction, type ProviderScope, type SequenceReceipt, type runObservationEffects } from "./run-observation-effects.ts"
import { estimateUsage, type UsageEstimation } from "./run-usage-estimator.ts"

export type CompactionTrigger = "manual" | "pressure" | "context-overflow"

export type { CompactionPort } from "./run-ports.ts"

export interface CompactionEffects {
  context(): ModelInvocationContext | undefined
  observer: ReturnType<typeof runObservationEffects> | undefined
  openScope(scope: ProviderScope): void
  finishScope(): SequenceReceipt | undefined
}

type CompactHook = { wave: Wave; trigger: CompactionTrigger }

type Dispatch = {
  forget: number[] | null; open: boolean; report: boolean; notify: boolean
  error: string | null; hookError: string | null; estimator: string
}
type Notice = { events?: AgentRunEvent[]; maintenanceObservation?: ObservationAction[]; providerScope?: ProviderScope }
type Update = (
  | { next: "complete"; checkpoint: CompactionResult; hook?: CompactHook }
  | { next: "overflow" | "return" }
  | { next: "reject" | "close"; failure: { message: string; code?: string } }
) & { modelReport?: ModelCallReport }

type Selected = { messages: Message[]; maxTokens: number; request: { system?: string }; includeTools: boolean; toolChoice: "none" }
type SummaryRoute = {
  provider: string; model: string; reasoningEffort?: string
  resolve: boolean; collect: boolean; collectCleanup: boolean; teardown: [string, string]
}
type Requested = (Selected & { next: "prepare" }) | { next: "stop"; stop: string } | { next: "return" }
type Selection = Requested | { next: "before"; hook: CompactHook }
type Action = Exclude<WireAction<"observe" | "estimate" | "pull" | "publish" | "receive">, { op: "throw" | "await" }>
function submit(engine: CompactionPort, value: object, key: object = {}): Action {
  return JSON.parse(engine.commitCompaction(JSON.stringify({ key, value } satisfies WireReply<object, object>)))
}

export async function performCompaction(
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
  if (!engine.canCompact()) return null
  const policy = { ...inputPolicy }
  const { registry } = owner.options
  const lifetime = new AbortController()
  const scope = runAbortScope(lifetime, parent)
  const { signal } = scope
  const { summaryTimeoutMs, teardownTimeoutMs } = policy
  const timer = summaryTimeoutMs === undefined ? undefined : summaryTimer(summaryTimeoutMs)
  const timeout = timer && setTimeout(() => lifetime.abort(new Error(timer.message)), timer.duration)
  const id = runTraceId()
  let selected = false
  let modelReport: ModelCallReport | undefined
  const effects = delivery.effects
  const key = { observer: !!effects?.observer, scope: !!effects, hooks: delivery.lifecycle !== undefined }
  const commit = (receipt: object) => submit(engine, { id, stamp: runStamp(), ...receipt }, key)
  const ports = {
    observe: (packet: Notice) => effects!.observer!.dispatch(packet.maintenanceObservation!),
    receive: (packet: Notice, dispatch: Dispatch & { next: string }) => Object.assign(packet, { dispatch, next: dispatch.next }),
    publish(packet: Update & Notice, dispatch: Dispatch & { next: string }) {
      if (dispatch.report) delivery.summaryReport?.(packet.modelReport!)
      if (dispatch.notify) delivery.notify?.(packet.events)
      return ports.receive(packet, dispatch)
    },
  }
  async function receive<T>(action: Action, callbacks: object = ports): Promise<T & Notice & { dispatch: Dispatch }> {
    for (;;) {
      if (action.op === "finish") return performWire(action, callbacks)
      const [packet, dispatch] = action.args as [Notice, Dispatch]
      for (const span of dispatch.forget ?? []) effects!.observer!.forgetSpan(span)
      if (dispatch.error) throw new Error(dispatch.error)
      if (dispatch.open) effects!.openScope(packet.providerScope!)
      if (action.op === "emit") return performWire(action, callbacks)
      if (action.key === "observe") {
        const replies = performWire<ObservationReply[] | Promise<ObservationReply[]>>(action, callbacks)
        action = commit({ observations: observationReceipts(replies instanceof Promise ? await replies : replies) })
      } else {
        action = await performWire<Promise<Action>>(action, callbacks)
      }
    }
  }
  async function notifyHook({ hookError }: Dispatch, { wave, trigger }: CompactHook, summary?: string) {
    if (hookError) throw new Error(hookError)
    const registration = delivery.lifecycle!
    const hook = await performLifecycleWave(registration.callbacks, {
      wave, payload: { trigger, conversationId: owner.conversationId,
        ...(delivery.runId === undefined ? {} : { runId: delivery.runId }),
        ...(summary === undefined ? {} : { summary }) },
      foreground: signal, background: registration.signal,
      completeBackground: registration.completeBackground,
      retain() { throw new Error(sessionDiagnostics().hookReplacement) },
    })
    return commit({ hook })
  }
  try {
    const config = owner.callConfig(invocation)
    const base = await registry.resolveModelInfo(config.provider, config.model, signal)
    const budget = modelCompactionBudget(config, base)
    const route = performWire<SummaryRoute>(commit({ routing: {
      provider: config.provider, model: config.model, trigger: delivery.trigger,
      summarizationProvider: policy.summarizationProvider, summarizationModel: policy.summarizationModel,
      summarizationEffort: policy.summarizationEffort,
      teardown: String(teardownTimeoutMs), report: delivery.summaryReport !== undefined, observed: effects?.observer !== undefined,
    } }), ports)
    const { provider, model } = route
    const info = route.resolve ? await registry.resolveModelInfo(provider, model, signal) : base
    const output = info.maxOutputTokens
    const contextWindow = info.context === undefined ? undefined : info.context.contextWindow
    const system = owner.systemInstructions(delivery.additionalInstructions)
    const { tools } = delivery
    signal.throwIfAborted()
    const encodedRequest = engine.selectCompaction(JSON.stringify({ key, value: [
      { id, provider, model, system, tools, trigger: delivery.trigger, stamp: runStamp() },
      policy, { budget, output, contextWindow },
    ] }))
    const selection = JSON.parse(encodedRequest) as Action
    if (selection.op === "finish") return null
    let request = await receive<Selection>(selection)
    if (request.next === "before") {
      const packet = await notifyHook(request.dispatch, request.hook)
      if (packet.op === "finish") return null
      request = await receive<Requested>(packet)
    }
    if (request.next === "stop") throw new LifecycleHookStop(request.stop)
    selected = true
    if (request.dispatch.notify) delivery.notify?.(request.events)
    if (request.next === "return") return null
    const context = effects?.context() ?? delivery.context
    const prepared = await registry.prepareCall({
      provider, model,
      ...(route.reasoningEffort === undefined ? {} : { reasoningEffort: ReasoningEffortId(route.reasoningEffort) }),
      maxTokens: request.maxTokens,
    }, signal, context)
    const options = { ...request.request, ...(request.includeTools ? { tools } : {}), toolChoice: request.toolChoice }
    const start = commit({ prepared: {
      envelope: { ...prepared.config, messages: [], ...options },
    } })
    if (start.op === "finish") {
      const rejection = performWire<{ message: string; code: string }>(start, ports)
      throw new ModelError(rejection.message, rejection.code)
    }
    const messages = deepFreeze(request.messages)
    const summaryRequest = { ...prepared.config, messages, ...options, signal }
    retainSummaryReplay(summaryRequest, messages)
    const reports = requireAgentRuntime().coreJsGlue("summaryDelivery", [{
      bindHandleMethods, route,
      missing: () => sessionDiagnostics().modelReceipt,
      report: () => handle.report,
      unsettled: () => snapshotUnsettledModelCall(iterator),
      finish: () => effects?.finishScope(),
      commit: (batch: object[], providerSequence: unknown) => commit({ batch, modelReport, providerSequence }),
    }]) as {
      state: { finished: boolean }
      pull(batch: unknown): Action | { op: "collectReport"; value: typeof handle.report }
      resume(): Action
      cleanup(settled: boolean): { op: "collectReport"; value: typeof handle.report } | { op: "unsettled"; value: ModelCallReport | undefined } | undefined
    }
    const handle = prepared.stream(summaryRequest, context)
    const iterator = handle[Symbol.asyncIterator]()
    const cursor = runModelCursor(iterator)
    try {
      const result = await receive<Update>(start, {
        ...ports,
        pull(packet: (Update & Notice) | null, dispatch: Dispatch & { next: string }) {
          if (packet) ports.publish(packet, dispatch)
          return pull()
        },
        async estimate(update: UsageEstimation, dispatch: Dispatch) {
          const estimator = owner.options.usagePolicy?.estimator
          if (estimator === undefined) throw new Error(dispatch.estimator)
          return commit({ estimatedUsage: await estimateUsage(estimator, update, summaryRequest, signal) })
        },
      })
      async function pull() {
        const batch = await applyEffects(signal, [modelBatchSize], max => cursor.pull(max, false, () => {}), results => results?.[0])
        signal.throwIfAborted()
        const step = reports.pull(batch)
        if (step.op !== "collectReport") return step
        modelReport = await step.value
        if (modelReport !== undefined) delivery.summaryReport?.(modelReport)
        return reports.resume()
      }
      if (result.next === "overflow") return null
      selected = result.next === "close"
      if (result.next === "complete") {
        if (result.hook !== undefined) {
          const reply = performWire<{ stop: string } | null>(await notifyHook(result.dispatch, result.hook, result.checkpoint.summary), ports)
          if (reply !== null) throw new LifecycleHookStop(reply.stop)
        }
        return deepFreeze(result.checkpoint)
      }
      if (result.next === "reject" || result.next === "close") {
        const { message, ...fields } = result.failure
        throw Object.assign(new Error(message), fields)
      }
      return null
    } finally {
      if (!reports.state.finished) {
        lifetime.abort(new Error(sessionDiagnostics().stopped))
        cursor.close(signal.reason)
        const cleanup = iterator.return?.()
        const settled = cleanup === undefined || await waitForSettlement(cleanup, teardownTimeoutMs)
        const receipt = reports.cleanup(settled)
        if (receipt) {
          modelReport = receipt.op === "collectReport" ? await receipt.value : receipt.value
          if (modelReport !== undefined) delivery.summaryReport?.(modelReport)
        }
        if (!settled) {
          throw new ModelError(...route.teardown)
        }
      }
    }
  } catch (error) {
    if (selected) {
      const update = await receive<Update>(commit({
        modelReport, providerSequence: effects?.finishScope(),
        aborted: signal.aborted, failure: error instanceof Error ? error.message : String(error),
      }))
      if (update.dispatch.notify) delivery.notify?.(update.events)
    }
    throw error
  } finally {
    clearTimeout(timeout)
    scope.dispose()
  }
}

export async function performRuntimeCompaction(
  owner: AgentSession,
  engine: CompactionPort,
  invocation: AgentInvocationOptions,
  inputPolicy: AgentCompactionConfig | false,
  tools: readonly ToolSchema[],
  invocationContext: { lifecycle?: AdmissionCallbacks | undefined; signal: AbortSignal; configuration?: RuntimeSessionConfiguration },
): Promise<RuntimeCompactionOutcome> {
  const id = runTraceId()
  const traceId = owner.options.trace?.traceId ?? runTraceId()
  const started = runStamp()
  const observation = owner.options.observation
  const boundary = observation === undefined ? undefined : "requiredBoundary" in observation
    ? { requiredBoundary: observation.requiredBoundary } : { defaultMode: observation.mode }
  const { signal, configuration } = invocationContext
  const correlation = {
    runId: id, traceId, spanId: runSpanId(), parentSpanId: owner.options.trace?.parentSpanId ?? null,
    sessionId: owner.conversationId, conversationId: owner.conversationId,
  }
  let modelReport: ModelCallReport | undefined
  let result: CompactionResult | null = null
  let failure: unknown
  let caught: { aborted: boolean; empty: boolean } | undefined
  try {
    signal.throwIfAborted()
    const policy = inputPolicy === false ? false : { ...inputPolicy }
    const enabled = performWire<false | { trigger: CompactionTrigger; owner: "agent-run" }>(submit(engine, { id, stamp: started, setting: policy }), {})
    if (enabled) result = await performCompaction(owner, engine, invocation, policy as AgentCompactionConfig, signal, {
      trigger: enabled.trigger, tools, lifecycle: invocationContext.lifecycle,
      summaryReport: report => { modelReport = report },
      context: configuration === undefined ? undefined : {
        agentId: owner.definition.id,
        ...(owner.options.observation === undefined ? {} : { observation: owner.options.observation }),
        ...(owner.options.observationResource === undefined ? {} : { resource: owner.options.observationResource }),
        ...(owner.definition.providerOptions === undefined ? {} : { providerOptions: owner.definition.providerOptions }),
        correlation,
        ...(configuration.logger === undefined ? {} : { logger: configuration.logger(correlation) }),
        terminalCheckpointOwner: enabled.owner,
      },
    })
  } catch (error) {
    caught = { aborted: signal.aborted, empty: error == null }
    failure = error
  }
  const packet = performWire(submit(engine, {
    id, stamp: runStamp(), modelReport,
    terminal: { traceId, started, caught, code: errorCodeOf(failure),
      observation: observation === undefined ? undefined : { mode: observation.mode, ...boundary },
    },
  }), {}) as { report: LegacyRunReport; failure?: Diagnostic }
  if (packet.failure) failure = hostError(packet.failure)
  return Object.freeze({ result, report: packet.report, failure })
}
