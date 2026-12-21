import { observationScope, type ProviderScope } from "./run-observation-effects.ts"
import { waitForHost } from "./run-host-wait.ts"
import { performWire } from "./host-executor.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { streamTeardown } from "./run-settlement.ts"
import { ModelError } from "../../errors/model-error.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import { normalizeModelFailure } from "../../errors/failure.ts"

type Interruption = {
  message: string
  code?: string
  modelReport?: ModelCallReport
  modelTiming?: ModelTiming
  teardownExpired?: true
  sealed?: true
}
function modelOutcome<T>(op: string, facts: object) {
  return effectReceipt<T>("modelOutcome", op, facts, {
    ModelError, snapshotUnsettledModelCall, errorCodeOf, messageOf, normalizeModelFailure,
    performWire, waitForHost, streamTeardown, runStamp,
    returnStream: (active: OpenStream) => active.iterator.return?.(),
    deferReturn: (active: OpenStream) => Promise.resolve().then(() => active.iterator.return?.()),
  })
}

import type { ModelCapabilities } from "./run-capabilities.ts"
import { captureModelEntry, type captureEffectEntry } from "./run-profiles.ts"
import type { ModelCallPolicyDecision } from "../../agent/accounting/contracts.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelCallReport, ModelInvocationContext } from "../../observation/report.ts"
import type { ModelRegistry } from "../../runtime/registry.ts"
import type { StreamChunk } from "../../stream/index.ts"
import { modelIdentity, runSpanId, runTraceId } from "./run-entropy.ts"
import { transportRegistration, runEngineAdapter } from "./run-engine-registry.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { streamTransport } from "./run-model-transport.ts"
import {
  attachModel, disposeModel, runStamp, type ModelClosed,
  type ModelCompletion, type ModelTiming, type OpenStream, type Stamp, type Timing,
} from "./run-model-io.ts"
export { runStamp, type ModelCompletion, type ModelClosed } from "./run-model-io.ts"

export type ModelOptions<D extends ModelCapabilities> = [
  invocationContext?: ModelInvocationContext,
  record?: (report: ModelCallReport, request: GenerateOptions) => Promise<ModelCallPolicyDecision>,
  direct?: D,
  firstModel?: ReturnType<typeof modelIdentity>,
]

export function runModelPort(
  registry: ModelRegistry,
  signal: AbortSignal,
  capabilities: ReturnType<typeof captureEffectEntry>,
  ...[invocationContext, record, direct, firstModel]: ModelOptions<ModelCapabilities>
) {
  const { rows } = capabilities
  let context: ModelInvocationContext | undefined = !capabilities.ownContext || direct === undefined ? invocationContext : {
    ...invocationContext, agentId: direct.agentId,
    correlation: {
      runId: direct.runId, traceId: direct.traceId, spanId: direct[rows.parent],
      conversationId: direct.conversationId, sessionId: direct[rows.session],
    },
    terminalCheckpointOwner: rows.owner,
  }
  const reports: ModelCallReport[] = []
  let observed: { scope: ProviderScope; lease: ReturnType<typeof observationScope> } | undefined
  const invocationContextForProvider = () => observed === undefined ? context : {
    ...context,
    ...(direct?.observation === undefined ? {} : { observation: direct.observation }),
    correlation: observed.scope.correlation, scope: observed.lease.scope,
  }
  function noteOutput(timing: Timing, chunk: StreamChunk) {
    if (timing.firstOutputMs === undefined && capabilities.outputs.has(chunk?.type)) {
      timing.firstOutputMs = performance.now() - timing.started.monotonicMs
    }
  }
  let stream: OpenStream | undefined
  let openedModel = false
  let modelReport: ModelCallReport | undefined
  let accountingStop: "required" | "unavailable" | undefined
  function remember(report: ModelCallReport) {
    reports.push(report)
    return report
  }
  const finishRegistryReport = (report: ModelCallReport, request: GenerateOptions) => {
    if (record === undefined) return remember(report)
    return record(report, request).then(decision => {
      accountingStop = rows.accounting[Number(!!decision?.usageRequired) | Number(!!decision?.usageUnavailable) << 1] ?? undefined
      return remember(decision?.report ?? report)
    })
  }

  let modelTiming: ModelTiming | undefined
  let lastRequest: GenerateOptions | undefined
  function finishModel(publication: OpenStream["publication"], report?: ModelCallReport, ended?: Stamp) {
    if (rows.finish[publication.kind][Number(report !== undefined)] === "timing") modelTiming = { ...publication.timing, ended: ended ?? runStamp() }
    else {
      const settled = finishRegistryReport(report!, (publication as Extract<typeof publication, { kind: "registry" }>).request)
      if (settled instanceof Promise) return settled
      modelReport = settled
    }
    return undefined
  }
  const modelFailure = (id: number, timing: Timing, error: unknown, chunks: StreamChunk[]): ModelCompletion => {
    stream = undefined
    modelTiming = { ...timing, ended: runStamp() }
    return modelOutcome("failure", { id, chunks, signal, error })
  }
  const pull = async (id: number, waitMs?: number): Promise<ModelCompletion> => {
    const active = stream
    if (active === undefined) throw new Error(rows.errors.noStream)
    const { timing } = active.publication
    const { chunks, eof, error, wait } = await active.cursor.pull(capabilities.batch, capabilities.progress, undefined, waitMs)
    if (stream !== active) throw signal.reason ?? new Error(rows.errors.closed)
    if (error !== undefined) {
      if (rows.failure[active.publication.kind] === "throw") throw error.reason
      active.dispose()
      return modelFailure(id, timing, error.reason, chunks)
    }
    if (eof) {
      stream = undefined
      active.dispose()
      const { publication } = active
      const report = publication.kind === "registry" ? await publication.handle.report : undefined
      const pending = finishModel(publication, report)
      if (pending) modelReport = await pending
    }
    return { kind: "model", id, chunks, eof, ...(wait === undefined ? {} : {
      wait: { callStartedAt: timing.started.monotonicMs, ...wait },
    }) }
  }
  const dispatch = (
    id: number, input: GenerateOptions, waitMs?: number, plan?: import("./run-commands.ts").Publication["step"]["plan"],
  ): ModelCompletion | Promise<ModelCompletion> => {
    const controller = new AbortController()
    const scope = runAbortScope(controller, signal)
    const call: GenerateOptions = { ...input, signal: scope.signal }
    openedModel = true
    modelReport = undefined
    accountingStop = undefined
    modelTiming = undefined
    if (direct?.usagePolicy !== undefined) lastRequest = call
    const ports = plan && rows.ports[plan]
    const adapter = ports?.adapter ? runEngineAdapter(registry, input.provider) : undefined
    const route = captureModelEntry(direct !== undefined, !!adapter, !!ports?.transport, context)
    const initial = firstModel
    firstModel = undefined
    const transport = route.transport
      ? transportRegistration(registry, input.provider) : undefined
    const port = rows.route[Number(route.adapter) | Number(!!transport) << 1]
    if (port === "registry") {
      try {
        const started = runStamp()
        const handle = registry.stream(call, invocationContextForProvider())
        const timing = { modelCallId: handle.modelCallId ?? initial?.modelCallId ?? runTraceId(), spanId: initial?.spanId ?? runSpanId(), started }
        stream = attachModel(handle, controller, scope.dispose, noteOutput, { kind: "registry", handle, request: input, timing })
      } catch (error) {
        scope.dispose()
        throw error
      }
      return pull(id, waitMs)
    }
    const { spanId, modelCallId } = initial ?? modelIdentity()
    const timing = { spanId, modelCallId, started: runStamp() }
    try {
      const providerContext = { ...context, correlation: { ...context?.correlation, parentSpanId: direct![rows.parent], spanId, modelCallId } }
      const chunks = port === "adapter" ? adapter!.stream(call, providerContext)
        : streamTransport(transport!, call, providerContext, timing)
      stream = attachModel(chunks, controller, scope.dispose, noteOutput, { kind: "direct", timing })
    } catch (error) {
      scope.dispose()
      return modelFailure(id, timing, error, [])
    }
    return pull(id, waitMs)
  }
  return {
    dispatch, pull, reports, invocationContextForProvider,
    beginObservationScope(scope: ProviderScope) {
      if (observed) throw new Error("An observation sequence is already borrowed")
      observed = { scope, lease: observationScope(scope.lease.nextSequence, scope.monotonicOrigin) }
    },
    takeObservationReceipt() {
      const current = observed
      observed = undefined
      return current && { id: current.scope.lease.id, nextSequence: current.lease.close() }
    },
    get openedModel() { return openedModel },
    get lastRequest() { return lastRequest },
    bindRunLogger(logger: SdkLogger) {
      if (record === undefined) context = { ...context, logger }
    },
    get report() { return modelReport },
    get accountingStop() { return accountingStop },
    get timing() { return modelTiming },
    closeForFailure(id: number, message: string, timeout: number): Promise<ModelClosed> {
      const active = stream
      stream = undefined
      return modelOutcome("close", { active, id, message, timeout, finish: finishModel, remember(report: ModelCallReport) { modelReport = report } })
    },
    interrupted(stamp: Stamp, timeoutMs: number) {
      return modelOutcome<Interruption | Promise<Interruption>>("interrupt", { active: stream, signal, stamp, timeout: timeoutMs, seal: direct?.sealing, record: record && finishRegistryReport, detach() { stream = undefined } })
    },
    close() {
      const active = stream
      stream = undefined
      return disposeModel(active, signal)
    },
  }
}
