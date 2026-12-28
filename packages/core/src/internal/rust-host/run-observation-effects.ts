import { toolContract } from "./tool-host-contract.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { performWire } from "./host-executor.ts"
import type { ObservationStart, ObservationAction, ObservationReply } from "./run-receipts.ts"
export type { ObservationStart, SequenceReceipt, ProviderScope, ObservationAction,
  ObservationReply } from "./run-receipts.ts"
import type { CorrelationContext, ObservationPort, ObservationResource,
  ObservationSpan } from "../../observation/index.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { SDK_VERSION, deepFreeze } from "../../primitives/index.ts"
import { captureLocalObservationEvents } from "./local-observation.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export function observationStart(
  port: ObservationPort, resource: ObservationResource | undefined, agentId: string, conversationId: string,
): ObservationStart {
  return effectReceipt("observationStart", port, resource, agentId, conversationId, SDK_VERSION, safeErrorRecord)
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
  const event = deepFreeze(action.event)
  const { eventId } = event
  if (!action.checkpoint) {
    const local = captureLocalObservationEvents(port, [event])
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
