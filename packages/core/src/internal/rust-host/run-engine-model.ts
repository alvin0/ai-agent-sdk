import { counters } from "./run-model-input.ts"
import { openContainedSpan, applyReceipt, deliverySummary, bindPhysicalAttempts,
  observationScope, type ProviderScope } from "./run-observation-effects.ts"
import type { DeliveryTracker } from "../../agent/accounting/ledger-support.ts"
import { isTraceId, isSpanId, createObservationRunScope, type ObservationRunScope,
  createOperationId, type CorrelationContext } from "../../observation/context.ts"
import { createCoreSpan, NOOP_OBSERVATION_PORT, validateCaptureReceipt,
  type DeliveryMode } from "../../observation/port.ts"
import { captureObservation, checkpointObservation, observationAsyncEffect,
  type ObservationFields } from "./observation.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { safeErrorRecord, type OperationStatus, type SafeErrorRecord } from "../../observation/event.ts"
import { trackUsageReportRow } from "../../observation/usage-report-rows.ts"
import { freezePacket } from "./freeze-packet.ts"
import { waitForHost } from "./run-host-wait.ts"
import { performWire } from "./host-executor.ts"
import { streamTeardown } from "./run-settlement.ts"
import { ModelError } from "../../errors/model-error.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import { normalizeModelFailure } from "../../errors/failure.ts"

import type { ModelCapabilities } from "./run-capabilities.ts"
import type { ModelCallPolicyDecision } from "../../agent/accounting/contracts.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { EndProviderAttemptInput, ProviderAttemptHandle, ModelCallReport,
  ModelInvocationContext } from "../../observation/report.ts"
import { modelIdentity, runSpanId, runTraceId } from "./run-entropy.ts"
import { transportRegistration, runEngineAdapter, type CallInput } from "./run-engine-registry.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { streamAdapter } from "../../runtime/model-stream.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import {
  attachModel, disposeModel, returnStream, runStamp, type ModelClosed, type ModelCompletion, type ModelTiming,
  type OpenStream,
} from "./run-model-io.ts"
export { runStamp, type ModelCompletion, type ModelClosed } from "./run-model-io.ts"

export type ModelOptions<D extends ModelCapabilities> = [
  invocationContext?: ModelInvocationContext,
  record?: (report: ModelCallReport, request: GenerateOptions) => Promise<ModelCallPolicyDecision>,
  direct?: D,
  firstModel?: ReturnType<typeof modelIdentity>,
]

type Interruption = Omit<import("./run-commands.ts").SessionAbort, "stamp" | "providerSequence" | "beforeModelDispatch">
export interface ModelPort {
  readonly openedModel: boolean
  interrupted(stamp: ReturnType<typeof runStamp>, timeout: number): Interruption | Promise<Interruption>
  dispatch(id: number, input: GenerateOptions, waitMs?: number, plan?: string): ModelCompletion
    | Promise<ModelCompletion>
  pull(id: number, waitMs?: number): Promise<ModelCompletion>
  reports: ModelCallReport[]
  invocationContextForProvider(): ModelInvocationContext | undefined
  beginObservationScope(scope: ProviderScope): void
  takeObservationReceipt(): { id: ProviderScope["lease"]["id"]; nextSequence: number } | undefined
  readonly report: ModelCallReport | undefined
  readonly accountingStop: "required" | "unavailable" | undefined
  readonly timing: ModelTiming | undefined
  closeForFailure(id: number, message: string, timeout: number): Promise<ModelClosed>
  close(): Promise<void>
}

// Preserve enumerable live getters without calling back into Rust for each read.
export const live = (get: () => unknown) => ({ get, enumerable: true, configurable: true })
type AttemptPorts = Pick<ModelInvocationContext,
  "declareProviderAttemptAccounting" | "startProviderAttempt" | "recordProviderRetry">

// The attempt members open on their first read. Most adapters never read them.
function adapterContext(context: ModelInvocationContext | undefined, parentSpanId: string | undefined,
  timing: ModelTiming, open: (timing: ModelTiming, traceId: string | undefined, host: object) => AttemptPorts) {
  const { spanId, modelCallId } = timing
  const correlation = Object.freeze({ ...context?.correlation, parentSpanId, spanId, modelCallId })
  let ports: AttemptPorts | undefined
  const late = (key: keyof AttemptPorts) => live(() => (ports ??= open(timing, correlation.traceId, modelPorts()))[key])
  return Object.freeze(Object.defineProperties({ ...context, correlation }, {
    declareProviderAttemptAccounting: late("declareProviderAttemptAccounting"),
    startProviderAttempt: late("startProviderAttempt"),
    recordProviderRetry: late("recordProviderRetry"),
  }))
}
export function modelPorts() {
  return { adapterContext, copy: (source: object) => ({ ...source }), ModelError, snapshotUnsettledModelCall,
    copyRequest: (source: GenerateOptions) => ({
      ...source, ...source.tools && { tools: source.tools.map(requestTool) },
    }),
    errorCodeOf, messageOf, normalizeModelFailure, safeErrorRecord,
    performWire, waitForHost, streamTeardown, runStamp, modelIdentity, runSpanId, runTraceId,
    transportRegistration, runEngineAdapter, runAbortScope, streamAdapter, deepFreeze, requireRustRuntime, attachModel,
    disposeModel, observationScope,
    completion: (kind: string, id: number, chunks: unknown[], eof: boolean) => ({ kind, id, chunks, eof }),
    registryStream: (kind: string, handle: object, request: object, timing: object) =>
      ({ kind, handle, request, timing }),
    returnStream,
    deferReturn: (active: OpenStream) => Promise.resolve().then(() => returnStream(active)),
  }
}

export function requestTool(tool: NonNullable<GenerateOptions["tools"]>[number]) {
  if (!("parameters" in tool)) return { ...tool }
  const parameters = structuredClone(tool.parameters)
  return { ...tool, parameters: Object.isFrozen(tool.parameters) ? freezePacket(parameters, true) : parameters }
}

export function modelCallPacket<T>(operation: string, facts: object): T {
  return JSON.parse(requireRustRuntime().modelCallPacket(operation, JSON.stringify(facts))) as T
}

export interface Plan {
  mode: DeliveryMode
  modeError?: string
  initial: Terminal
  owner: "model-call"
  duplicate: string
  auditError: string
  attemptAudit: boolean
  auditCode: string
  unavailable: string
  refused: object
  ledger: object
  mismatch: SafeErrorRecord
  tracker: DeliveryTracker
}

export interface Attempts extends Required<Pick<ModelInvocationContext,
  "startProviderAttempt" | "recordProviderRetry">> {
  declared: boolean
  awaitingFirstOutput: boolean
  markFirstOutput(time: number): void
  recordUsage(usage: unknown): void
  openEnds(): ProviderAttemptHandle["end"][]
  reportedAttempts(): AttemptUsageReport[]
  unsettledAttempts(at: string, now: number): AttemptUsageReport[]
}

type Parent = Partial<CorrelationContext> | undefined
function identity(source: Parent, key: "runId" | "modelCallId") {
  return typeof source?.[key] === "string" && source[key].length > 0 ? source[key] : createOperationId()
}

function bindPlan(port: typeof NOOP_OBSERVATION_PORT) {
  let mode: unknown, error: SafeErrorRecord | undefined
  try { mode = port.mode } catch (reason) { error = safeErrorRecord(reason) }
  const plan = modelCallPacket<Plan>("plan", { mode: typeof mode === "string" && mode })
  const { tracker } = plan
  if (plan.modeError) tracker.lastFailure = error ?? safeErrorRecord(new TypeError(plan.modeError))
  return plan
}

function callPort(input: CallInput) {
  return input.context?.observation ?? input.defaultObservation ?? NOOP_OBSERVATION_PORT
}

function callSpan(input: CallInput) {
  const key = input.context ?? {}, supplied = input.context?.correlation
  const runId = identity(supplied, "runId"), modelCallId = identity(supplied, "modelCallId")
  const scope = scopeFor(key, supplied?.runId === runId ? runId : undefined, input.context?.scope)
  const startedAt = new Date().toISOString(), started = modelClock()
  const port = callPort(input)
  const plan = bindPlan(port)
  const { tracker } = plan
  const parent = validParent(supplied)
  const correlation = correlationFields(supplied, modelCallId)
  const request = { name: "sdk.model.call" as const, runId, ...parent && { parent },
    correlation, startedAt, monotonicMs: scope.monotonicMs() }
  const span = port === NOOP_OBSERVATION_PORT ? createCoreSpan(request) : openContainedSpan(port, request, plan)
  return { input, runId, modelCallId, port, scope, plan, tracker, span, startedAt, started, mode: plan.mode }
}

function correlationFields(supplied: Parent, modelCallId: string) {
  const correlation: Partial<CorrelationContext> = { modelCallId }
  for (const name of ["conversationId", "turnId", "sessionId"] as const) {
    if (supplied?.[name] !== undefined) Object.assign(correlation, { [name]: supplied[name] })
  }
  return correlation
}

export const modelClock = () => globalThis.performance?.now() ?? Date.now()
export type Span = ReturnType<typeof callSpan>

function fields(host: Span, phase: string, data: object): ObservationFields {
  return [createOperationId(), host.scope.nextSequence(), "sdk.model.call", phase, new Date().toISOString(),
    host.scope.monotonicMs(), host.input.resource, host.span.correlation, data]
}

function bindCapture({ tracker, port }: Span) {
  return (event: ObservationFields) => {
    if (port === NOOP_OBSERVATION_PORT) return
    try {
      const receipt = validateCaptureReceipt(captureObservation(port, event), event[0])
      applyReceipt(tracker, receipt)
    } catch (reason) {
      tracker.rejected++
      tracker.lastFailure = safeErrorRecord(reason)
    }
  }
}

function bindAttempts(host: Span, capture: ReturnType<typeof bindCapture>) {
  let current: Attempts | undefined
  const create = () => current ??= bindPhysicalAttempts({ ...host, capture })
  return {
    get active() { return current },
    callbacks: {
      declareProviderAttemptAccounting() { create().declared = true },
      startProviderAttempt: (...args: Parameters<Attempts["startProviderAttempt"]>) =>
        create().startProviderAttempt(...args),
      recordProviderRetry: (...args: Parameters<Attempts["recordProviderRetry"]>) =>
        create().recordProviderRetry(...args),
    },
  }
}

export function bindCallHost(input: CallInput) {
  const host = callSpan(input)
  const { port, scope, span, plan } = host
  const capture = bindCapture(host), attempts = bindAttempts(host, capture)
  const invocation = { observation: port, resource: input.resource, correlation: span.correlation,
    terminalCheckpointOwner: input.context?.terminalCheckpointOwner ?? plan.owner, scope }
  for (const key of ["logger", "agentId", "providerOptions"] as const) {
    if (input.context?.[key] !== undefined) Object.assign(invocation, { [key]: input.context[key] })
  }
  const context: ModelInvocationContext = Object.freeze({ ...invocation, ...attempts.callbacks })
  capture(fields(host, "start", { provider: input.options.provider, model: input.options.model, operation: "stream" }))
  return { ...host, capture, context, attempts }
}

type Host = ReturnType<typeof bindCallHost>
export type Terminal = { status: OperationStatus; error?: SafeErrorRecord; failure: boolean }
export type Evidence = {
  sent: boolean; status: OperationStatus; error?: SafeErrorRecord | undefined; first?: number
  finishReason?: string; usage?: unknown
}

function dispatched(input: CallInput, sent: boolean) {
  if (input.registry) return sent
  return input.dispatchState() !== "not-sent"
}

function closeAttempts(host: Host, state: Evidence, ended: string) {
  if (state.status === host.plan.initial.status) state.error ??= Object.freeze(host.plan.initial.error!)
  for (const close of host.attempts.active?.openEnds() ?? []) {
    const terminal = modelCallPacket<{ result: EndProviderAttemptInput }>("attempt", { op: "abandon",
      status: state.status, sent: dispatched(host.input, state.sent) })
    close({ ...terminal.result, ...state.error && { error: state.error } })
  }
  try { host.span.end(state.status, ended, host.scope.monotonicMs()) }
  catch (reason) { host.tracker.lastFailure = safeErrorRecord(reason) }
}

type Receipt = Pick<ModelCallReport, "durationMs" | "firstOutputMs" | "status" | "dispatchState" |
  "coverage" | "reported" | "possiblyBilledAttemptsWithoutUsage" | "authoritative" | "error"> &
  { order: number[]; checkpoint: boolean }

export function callReceipt(host: Host, state: Evidence, unsettled: boolean) {
  const { input, context, started, mode } = host
  const endedAt = new Date().toISOString(), ended = modelClock()
  if (!unsettled) closeAttempts(host, state, endedAt)
  const accounting = host.attempts.active
  const attempts = (unsettled ? accounting?.unsettledAttempts(endedAt, ended) : accounting?.reportedAttempts()) ?? []
  const result = modelCallPacket<Receipt>("report", { started, ended, first: state.first, mode,
    status: state.status, unsettled, owner: context.terminalCheckpointOwner, usage: counters(state.usage),
    route: input.routePresent, sent: dispatched(input, state.sent), declared: accounting?.declared,
    attempts: attempts.map(({ coverage, dispatchState, reported, attemptNumber }) =>
      ({ coverage, dispatchState, reported, attemptNumber })) })
  const { status, durationMs, dispatchState, coverage, reported } = result
  const data = { status, durationMs, ...state.finishReason !== undefined && { finishReason: state.finishReason },
    dispatchState, coverage }
  return { ...result, attempts: result.order.map(i => attempts[i]!), data, endedAt, reported }
}

type Summary = ReturnType<typeof callReceipt>
export function callReport(host: Host, state: Evidence, result: Summary, unsettled: boolean): ModelCallReport {
  const { input, span, startedAt, runId, modelCallId, port, tracker, mode } = host
  const { traceId, spanId } = span.correlation
  const { firstOutputMs, reported, attempts, possiblyBilledAttemptsWithoutUsage, authoritative } = result
  const error = unsettled ? result.error : state.error ?? result.error
  const report = deepFreeze<ModelCallReport>({ runId, traceId, modelCallId, spanId, provider: input.options.provider,
    ...input.providerFamily !== undefined && { providerFamily: input.providerFamily },
    ...input.providerPluginId !== undefined && { providerPluginId: input.providerPluginId },
    model: input.options.model, status: result.status, startedAt, endedAt: result.endedAt,
    durationMs: result.durationMs, ...firstOutputMs != null && { firstOutputMs },
    ...state.finishReason !== undefined && { finishReason: state.finishReason },
    dispatchState: result.dispatchState!, coverage: result.coverage, reported, attempts,
    possiblyBilledAttemptsWithoutUsage, authoritative, delivery: deliverySummary(port, mode, tracker),
    ...error && { error } })
  return trackUsageReportRow(report)
}

export function endCall(host: Host, summary: Summary) {
  const event = fields(host, "end", { ...summary.data, reported: { ...summary.reported },
    attemptCount: summary.attempts.length })
  if (summary.checkpoint) return terminalCheckpoint(host, event)
  host.capture(event)
  return undefined
}

async function terminalCheckpoint({ tracker, port, mode, plan }: Host, event: ObservationFields) {
  tracker.pending++
  let status: string | undefined, durable: boolean | undefined
  try {
    const raw = port.checkpoint
      ? await observationAsyncEffect("checkpoint", () => checkpointObservation(port, event))
      : { eventId: event[0], ...plan.refused }
    const receipt = validateCaptureReceipt(raw, event[0])
    applyReceipt(tracker, receipt)
    ;({ status, durable } = receipt)
  } catch (error) {
    tracker.rejected++
    tracker.lastFailure = safeErrorRecord(error)
  }
  tracker.pending--
  const reply = modelCallPacket<{ audit: boolean; failure?: SafeErrorRecord }>("checkpoint", { status, durable, mode })
  if (reply.failure) tracker.lastFailure = Object.freeze(reply.failure)
  return reply.audit
}

const scopes = new WeakMap<object, Map<string, ObservationRunScope>>()
export function scopeFor(key: object, id: string | undefined, supplied?: ObservationRunScope) {
  if (supplied !== undefined) return supplied
  if (id === undefined) return createObservationRunScope()
  let owned = scopes.get(key)
  if (!owned) scopes.set(key, owned = new Map())
  const existing = owned.get(id)
  if (existing) return existing
  const scope = createObservationRunScope()
  owned.set(id, scope)
  return scope
}

function validParent(value: Parent) {
  if (!value || !isTraceId(value.traceId) || !isSpanId(value.spanId)
    || typeof value.runId !== "string" || !value.runId.length) return
  const { traceId, spanId } = value
  const parentSpanId = value.parentSpanId === null || isSpanId(value.parentSpanId) ? value.parentSpanId : null
  const parent = { traceId, spanId, parentSpanId, runId: value.runId }
  for (const key of ["conversationId", "turnId", "modelCallId", "attemptId", "toolCallId",
    "providerRequestId", "sessionId"] as const) {
    if (value[key] !== undefined) Object.assign(parent, { [key]: value[key] })
  }
  return parent
}
