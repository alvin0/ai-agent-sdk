import { performWire, type WireAction } from "./host-executor.ts"
import type { ObservationStart, ObservationAction, ObservationReply } from "./run-receipts.ts"
export type { ObservationStart, SequenceReceipt, ProviderScope, ObservationAction,
  ObservationReply } from "./run-receipts.ts"
import type { ObservationEvent, ObservationPort, ObservationResource,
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
  return effectReceipt<{
    spans: Extract<ObservationReply, { handle: number }>[]
    captures: Extract<ObservationReply, { eventId: string }>[]
  }>("observationReceipts", replies)
}

// A private diagnostics port can receive the already detached event directly.
// Other ports still see the ordinary call with its original receiver.
function observe(action: WireAction, port: object) {
  if (action.op === "callUser" && action.key === "capture") {
    const local = captureLocalObservationEvents(port, action.args as readonly ObservationEvent[])
    if (local) return local[0]
  }
  return performWire(action, port)
}

export function runObservationEffects(port: ObservationPort) {
  const spans = new Map<number, ObservationSpan["end"]>()
  const host = { spans, port, deepFreeze, safeErrorRecord, performWire: observe }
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
