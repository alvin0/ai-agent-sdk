import { performWire, type WireAction, type WireReply } from "./host-executor.ts"

export type Boundary<T, X> = {
  action: WireAction<string, unknown[], T>
  signal?: boolean
  ticket?: unknown
  error?: X
  checkAbort?: boolean
}
type Receipt = { ticket: unknown; reply: WireReply<string, { failed: boolean; value: unknown; aborted: boolean }> }

/** A callback and its settlement occupy one existing operation boundary.
 * Keep thrown values local, including undefined. Resume before propagating. */
export async function runCallbacks<T, X>(packet: Boundary<T, X>, signal: AbortSignal,
  capabilities: object, resume: (receipt: Receipt) => Boundary<T, X>, error: (fault: X) => Error): Promise<T> {
  let original: unknown
  while (packet.action.op === "callUser") {
    const { action, ticket } = packet
    if (packet.signal) action.args.push(signal)
    let failed = false, value: unknown
    try { value = await performWire(action, capabilities) }
    catch (thrown) { failed = true; original = thrown }
    packet = resume({ ticket, reply: { key: action.key, value: { failed, value, aborted: signal.aborted } } })
    if (signal.aborted && packet.checkAbort) signal.throwIfAborted()
  }
  return performWire<T>(packet.action, { original, get error() { return error(packet.error!) } })
}
