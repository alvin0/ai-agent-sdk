import { attemptStart, attemptEnd, attemptReport, retryEvent } from "../../runtime/model-call-attempts.ts"
import { snapshotObservationSpan, validateCaptureReceipt, createCoreSpan,
  type CaptureReceipt, type DeliveryMode, type ObservationDeliverySummary } from "../../observation/port.ts"
import type { DeliveryTracker } from "../../agent/accounting/ledger-support.ts"
import { AgentSdkError } from "../../errors/agent-sdk-error.ts"
import { createOperationId } from "../../observation/context.ts"
import type { ProviderAttemptHandle, EndProviderAttemptInput } from "../../observation/report.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import type { SafeErrorRecord } from "../../observation/event.ts"
import { recordReceiver, checkpointObservation, observationAsyncEffect, type ObservationFields } from "./observation.ts"
import { counters } from "./run-model-input.ts"
import { modelCallPacket, modelClock, type Span, type Plan, type Attempts } from "./run-engine-model.ts"
import type { EngineSession } from "./run-ports.ts"
import type { SessionStart } from "./run-commands.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { toolContract } from "./tool-host-contract.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { performWire } from "./host-executor.ts"
import type { ObservationStart, ObservationAction, ObservationReply } from "./run-receipts.ts"
export type { ObservationStart, SequenceReceipt, ProviderScope, ObservationAction,
  ObservationReply } from "./run-receipts.ts"
import { safeErrorRecord, type CorrelationContext, type ObservationEvent, type ObservationPort,
  type ObservationResource, type ObservationSpan } from "../../observation/index.ts"
import { SDK_VERSION, deepFreeze } from "../../primitives/index.ts"
import { captureLocalObservationEvents } from "./local-observation.ts"
import { effectReceipt } from "./run-effect-binding.ts"

const resident = new WeakSet<ObservationStart>()
const sources = new WeakMap<object, EngineSession>()

export function encodeSessionStart(input: SessionStart) {
  const { observation } = input
  if (observation && resident.has(observation)) {
    return JSON.stringify({ ...input, observation: { ...observation, resident: true }, retainMessages: true })
  }
  return JSON.stringify({ ...input, retainMessages: true })
}

export function sessionDecoder(engine: EngineSession) {
  return (packet: string) => {
    const result = decodeRunPublication(packet)
    result.observations?.forEach(action => {
      if (action.kind === "capture" && "ticket" in action.event) sources.set(action.event, engine)
    })
    return result
  }
}

export function observationStart(
  port: ObservationPort, resource: ObservationResource | undefined, agentId: string, conversationId: string,
): ObservationStart {
  const start = effectReceipt<ObservationStart>("observationStart",
    port, resource, agentId, conversationId, SDK_VERSION, safeErrorRecord)
  if (recordReceiver(port)) resident.add(start)
  return start
}

export function observationReceipts(replies: readonly ObservationReply[]) {
  return { spans: replies.filter(reply => "handle" in reply), captures: replies.filter(reply => "eventId" in reply) }
}

function failed(action: ObservationAction, cause: unknown): ObservationReply {
  const error = safeErrorRecord(cause)
  return action.kind === "capture"
    ? { kind: "capture-failed", eventId: action.event.eventId, error }
    : { kind: "span-failed", handle: action.handle, error }
}

function captured(eventId: string, value: unknown): ObservationReply {
  if (typeof value !== "object" || !value) return { kind: "capture", eventId, receipt: null }
  const text = (v: unknown) => typeof v === "string" ? v : null
  try {
    const { eventId: id, status, durable, boundary, reason } = value as Record<string, unknown>
    return { kind: "capture", eventId, receipt: {
      eventId: text(id), status: text(status), durable: typeof durable === "boolean" ? durable : null,
      boundary: text(boundary), reason: reason === undefined ? undefined : text(reason),
    } }
  } catch {
    return { kind: "capture-failed", eventId, error: toolContract().observation.unreadable }
  }
}

function capture(port: ObservationPort, action: Extract<ObservationAction, { kind: "capture" }>) {
  const { eventId } = action.event
  let event = action.event
  if ("ticket" in event) {
    const engine = sources.get(event)!
    sources.delete(event)
    const receiver = recordReceiver(port)
    if (receiver) {
      const receipt = receiver.take(engine, eventId, action.checkpoint)
      if (!(receipt instanceof Promise)) return captured(eventId, receipt)
      return receipt.then(result => captured(eventId, result), error => failed(action, error))
    }
    event = JSON.parse(engine.readRecord(eventId)) as ObservationEvent
  }
  deepFreeze(event)
  if (!action.checkpoint) {
    const local = "ticket" in action.event ? undefined : captureLocalObservationEvents(port, [event])
    return captured(eventId, local ? local[0] : performWire({ op: "callUser", key: "capture", args: [event] }, port))
  }
  if (port.checkpoint === undefined) return captured(eventId, { eventId, ...toolContract().observation.unavailable })
  const pending = performWire({ op: "callUser", key: "checkpoint", args: [event] }, port)
  return Promise.resolve(pending).then(value => captured(eventId, value), error => failed(action, error))
}

function open(port: ObservationPort, action: Extract<ObservationAction, { kind: "open" }>,
  spans: Map<number, ObservationSpan["end"]>): ObservationReply {
  const { input, handle } = action
  const spec = toolContract().observation
  if (spans.has(handle)) throw new Error(spec.duplicate)
  if (input.parent != null) deepFreeze(input.parent)
  const span = performWire<ObservationSpan>({ op: "callUser", key: "openSpan", args: [input] }, port)
  const { correlation: live, traceparent, end } = span
  if (typeof end !== "function" || typeof traceparent !== "string") throw new TypeError(spec.invalid)
  const fields = spec.keys.map(key => {
    const value = live[key]
    return value == null || typeof value === "string" ? value : false
  })
  const correlation = toolPolicy<CorrelationContext | null>("spanFields", fields)
  if (!correlation) throw new TypeError(spec.invalid)
  spans.set(handle, end.bind(span))
  return { kind: "open", handle, correlation, traceparent }
}

export function runObservationEffects(port: ObservationPort, spans = new Map<number, ObservationSpan["end"]>()) {
  function one(action: ObservationAction): ObservationReply | Promise<ObservationReply> {
    try {
      if (action.kind === "capture") return capture(port, action)
      if (action.kind === "open") return open(port, action, spans)
      const end = spans.get(action.handle)
      spans.delete(action.handle)
      end?.(action.status, action.endedAt, action.monotonicMs)
      return { kind: "end", handle: action.handle }
    } catch (error) { return failed(action, error) }
  }
  function dispatch(actions: readonly ObservationAction[]) {
    const replies: ObservationReply[] = []
    function advance(): ObservationReply[] | Promise<ObservationReply[]> {
      while (replies.length < actions.length) {
        const reply = one(actions[replies.length]!)
        if (reply instanceof Promise) return reply.then(done => { replies.push(done); return advance() })
        replies.push(reply)
      }
      return replies
    }
    return advance()
  }
  return { dispatch, forgetSpan: (handle: number) => spans.delete(handle) }
}

export function observationScope(nextSequence: number, origin: number) {
  let value = nextSequence
  let closed = false
  const scope = Object.freeze({
    nextSequence() {
      if (closed) throw new RangeError("observation sequence is closed")
      if (!Number.isSafeInteger(value)) throw new RangeError("observation sequence exhausted")
      return value++
    },
    monotonicMs() {
      const now = performance.now()
      const elapsed = typeof now === "number" && typeof origin === "number" ? now - origin : NaN
      return elapsed < 0 ? 0 : elapsed
    },
  })
  return { scope, close() { closed = true; return value } }
}

type Physical = Span & { capture(event: ObservationFields): void }
type Row = Parameters<typeof attemptReport>[1] & { attemptSpan: ObservationSpan }
type Detail = Pick<AttemptUsageReport, "coverage" | "reported"> & { needsFinal: boolean; error?: SafeErrorRecord }
type Checkpoint = { failure?: SafeErrorRecord; rejected: boolean; audit: boolean }

async function auditAttempt(host: Physical, event: ObservationFields, span: ObservationSpan, signal?: AbortSignal) {
  const { tracker, port, mode, plan } = host
  tracker.pending++
  let reason: { cause: unknown } | undefined
  try {
    const raw = port.checkpoint
      ? await observationAsyncEffect("checkpoint", () => checkpointObservation(port, event, signal))
      : { eventId: event[0], ...plan.refused }
    const receipt = validateCaptureReceipt(raw, event[0])
    tracker.pending--
    applyReceipt(tracker, receipt)
    const { status, durable } = receipt
    const result = modelCallPacket<Checkpoint>("checkpoint", { mode, status, durable, attempt: true })
    if (!result.audit) return
    if (result.rejected) tracker.rejected++
    if (result.failure) tracker.lastFailure = Object.freeze(result.failure)
  } catch (cause) {
    if (tracker.pending) tracker.pending--
    if (cause instanceof AgentSdkError && cause.code === plan.auditCode) throw cause
    tracker.rejected++
    tracker.lastFailure = safeErrorRecord(cause)
    reason = { cause }
  }
  span.end("rejected", new Date().toISOString(), host.scope.monotonicMs())
  throw new AgentSdkError(plan.unavailable, plan.auditCode, reason)
}

type Book = { ledger: object; target: number; awaitingFirstOutput: boolean }
type Fields = Record<string, unknown>
function attemptBook(plan: Plan) {
  let book: Book = { ledger: plan.ledger, target: 0, awaitingFirstOutput: false }
  function step<T>(op: string, facts?: object) {
    const receipt = modelCallPacket<Book & { result: T }>("attempt", { op, ledger: book.ledger, ...facts })
    book = receipt
    return receipt.result
  }
  return { step, get state() { return book } }
}

type BookPort = ReturnType<typeof attemptBook>
function captureTerminal(input: EndProviderAttemptInput, book: BookPort) {
  const reported = counters(input.reported), notSent = input.dispatchState === "not-sent"
  const result = book.step<Detail>("validate", { reported, notSent })
  if (result.needsFinal && input.usageFinal === false) {
    return book.step<Detail>("validate", { reported, notSent, provisional: true })
  }
  return result
}

function closePhysical(host: Physical, book: BookPort, row: Row, input: EndProviderAttemptInput) {
  const at = new Date().toISOString()
  const time = book.step<{ duration: number; first?: number }>("begin", { id: row.attemptNumber, time: modelClock() })
  const { duration, first } = time
  const detail = captureTerminal(input, book)
  const { reported, coverage } = detail
  const error = input.error ?? detail.error ?? undefined
  const span = row.attemptSpan
  span.end(input.status, at, host.scope.monotonicMs())
  const correlation = input.providerRequestId === undefined ? span.correlation
    : deepFreeze({ ...span.correlation, providerRequestId: input.providerRequestId })
  host.capture(attemptEnd(input as unknown as Fields, host, createOperationId(), correlation,
    row, at, duration, coverage, reported, error) as ObservationFields)
  const report = attemptReport(input as unknown as Fields, row, at, duration, first ?? undefined,
    coverage, reported, error) as AttemptUsageReport
  book.step("finish", { id: row.attemptNumber })
  return report
}

function supplement(book: BookPort, report: AttemptUsageReport, stream?: Detail) {
  if (!stream) return report
  const detail = book.step<Detail>("validate", { reported: { ...stream.reported, ...report.reported },
    previous: report.coverage, invalid: Boolean(stream.error) })
  const error = report.error ?? stream.error ?? detail.error
  return { ...report, coverage: detail.coverage, reported: detail.reported, ...error && { error } }
}

type Pending = { row: Row; started: number; end: ProviderAttemptHandle["end"] }

export function bindPhysicalAttempts(host: Physical): Attempts {
  const { runId, modelCallId, port, scope, plan } = host
  const book = attemptBook(plan)
  const active = new Map<number, Pending>(), reports = new Map<number, AttemptUsageReport>()
  const usage = new Map<number, Detail>()
  const closed = () => [...reports].map(([id, row]) => supplement(book, row, usage.get(id)))
  function bindEnd(row: Row) {
    return (input: EndProviderAttemptInput) => {
      const id = row.attemptNumber
      const previous = reports.get(id)
      if (previous) return previous
      const report = closePhysical(host, book, row, input)
      reports.set(id, report)
      active.delete(id)
      return report
    }
  }
  return {
    declared: false,
    get awaitingFirstOutput() { return book.state.awaitingFirstOutput },
    markFirstOutput(time) { book.step("first", { time }) },
    recordUsage(source) {
      const id = book.state.target
      if (id) usage.set(id, book.step("validate", { reported: counters(source) }))
    },
    openEnds() { return [...active.values()].map(item => item.end) },
    reportedAttempts: closed,
    unsettledAttempts(endedAt, time) {
      const result = closed()
      for (const [id, { row, started }] of active) {
        const detail = book.step<AttemptUsageReport>("pending", { start: started, time })
        result.push(supplement(book, { ...detail, endedAt, attemptId: row.attemptId, attemptNumber: id,
          spanId: row.attemptSpan.correlation.spanId, startedAt: row.attemptStartedAt,
          origin: row.attemptInput["origin"] as string }, usage.get(id)))
      }
      return result
    },
    recordProviderRetry(input) {
      const fields = retryEvent(input as unknown as Fields, host, createOperationId(), host.span.correlation)
      host.capture(fields as ObservationFields)
    },
    async startProviderAttempt(input, signal) {
      const id = book.step<number>("reserve")
      const attemptId = createOperationId(), startedAt = new Date().toISOString(), started = modelClock()
      const span = openContainedSpan(port, { name: "sdk.provider.attempt", runId, parent: host.span.correlation,
        correlation: { modelCallId, attemptId }, startedAt, monotonicMs: scope.monotonicMs() }, plan)
      const attemptInput = input as unknown as Fields
      const event = attemptStart(attemptInput, host, createOperationId(), span.correlation,
        startedAt, id, "not-sent") as ObservationFields
      if (plan.attemptAudit) await auditAttempt(host, event, span, signal)
      else host.capture(event)
      const row = { attemptInput, attemptNumber: id, attemptId, attemptStartedAt: startedAt, attemptSpan: span }
      const end = bindEnd(row)
      active.set(id, { row, started, end })
      book.step("admit", { id, time: started })
      return Object.freeze({ attemptId, attemptNumber: id, traceparent: span.traceparent, end })
    },
  }
}

export function applyReceipt(tracker: DeliveryTracker, { status, boundary }: CaptureReceipt) {
  const { reached, accepted, rejected, pending } = tracker
  const facts = { tracker: { reached, accepted, rejected, pending }, next: { status, boundary } }
  Object.assign(tracker, modelCallPacket<DeliveryTracker>("receipt", facts))
}

export function deliverySummary(mode: DeliveryMode, tracker: DeliveryTracker) {
  const { lastFailure, ...counts } = tracker
  const summary = modelCallPacket<ObservationDeliverySummary>("delivery", { tracker: counts, mode })
  return lastFailure === undefined ? summary : { ...summary, lastFailure }
}

export function openContainedSpan(port: ObservationPort, input: Parameters<ObservationPort["openSpan"]>[0],
  { tracker, mismatch }: Plan) {
  try {
    const raw = port.openSpan(input)
    const span = snapshotObservationSpan(raw)
    if (span && span.correlation.runId === input.runId
      && span.correlation.modelCallId === input.correlation?.modelCallId) {
      let ended = false
      return Object.freeze({ correlation: span.correlation, traceparent: span.traceparent,
        end(...args: Parameters<ObservationSpan["end"]>) {
          if (ended) return
          ended = true
          try { span.end(...args) } catch (cause) { tracker.lastFailure = safeErrorRecord(cause) }
        } })
    }
    tracker.lastFailure = Object.freeze(mismatch)
  } catch (cause) { tracker.lastFailure = safeErrorRecord(cause) }
  return createCoreSpan(input)
}
