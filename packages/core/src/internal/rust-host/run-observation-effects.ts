import { performWire } from "./host-executor.ts"
import type { ObservationStart, ObservationAction, ObservationReply } from "./run-receipts.ts"
export type { ObservationStart, SequenceReceipt, ProviderScope, ObservationAction,
  ObservationReply } from "./run-receipts.ts"
import type { ObservationPort, ObservationResource, ObservationSpan } from "../../observation/index.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { SDK_VERSION, deepFreeze } from "../../primitives/index.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export function observationStart(
  port: ObservationPort, resource: ObservationResource | undefined, agentId: string, conversationId: string,
): ObservationStart {
  return effectReceipt("observationStart", port, resource, agentId, conversationId, SDK_VERSION, safeErrorRecord)
}

export function observationReceipts(replies: readonly ObservationReply[]) {
  return effectReceipt<{
    spans: Extract<ObservationReply, { handle: number }>[]
    captures: Extract<ObservationReply, { eventId: string }>[]
  }>("observationReceipts", replies)
}

export function runObservationEffects(port: ObservationPort) {
  const spans = new Map<number, ObservationSpan["end"]>()
  const host = { spans, port, deepFreeze, safeErrorRecord, performWire }
  function dispatch(actions: readonly ObservationAction[]): ObservationReply[] | Promise<ObservationReply[]> {
    return actions.length ? effectReceipt("observe", host, actions) : []
  }
  return { dispatch, forgetSpan: (handle: number) => spans.delete(handle) }
}

export function observationScope(nextSequence: number, origin: number) {
  return effectReceipt<{ scope: { nextSequence(): number; monotonicMs(): number }; close(): number }>(
    "observationScope", nextSequence, origin,
  )
}
