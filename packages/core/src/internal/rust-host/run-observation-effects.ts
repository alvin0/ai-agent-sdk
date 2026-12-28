import type { EngineSession } from "./run-ports.ts"
import type { SessionStart } from "./run-commands.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { recordReceiver } from "./observation.ts"
import { toolContract } from "./tool-host-contract.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { performWire } from "./host-executor.ts"
import type { ObservationStart, ObservationAction, ObservationReply } from "./run-receipts.ts"
export type { ObservationStart, SequenceReceipt, ProviderScope, ObservationAction,
  ObservationReply } from "./run-receipts.ts"
import type { CorrelationContext, ObservationEvent, ObservationPort, ObservationResource,
  ObservationSpan } from "../../observation/index.ts"
import { safeErrorRecord } from "../../observation/index.ts"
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
  return effectReceipt<{ scope: { nextSequence(): number; monotonicMs(): number }; close(): number }>(
    "observationScope", nextSequence, origin,
  )
}
