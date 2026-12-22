import type { SessionDelivery } from "./run-leases.ts"
import type { Publication, RunEffects, SessionReceipt, SessionRunPort, SessionStart, TerminalPublication } from "./run-commands.ts"
import { submitSession } from "./run-session-receipts.ts"
import { nextSessionCommand } from "./run-publication.ts"

type Work<T> = T | Promise<T>

// One wave per ready member. Never await an unrelated member inside the
// batch, or issue a second command before its consumer accepts the first.
export interface Waiting {
  route: "persist" | "cancel" | "listen"
  memory?: import("./run-team-memory.ts").MemoryCall
  effect: number
  delayMs: number | null
  cancellation?: { cancellation: number; target: number }
}
export type MemberPublication = Publication & { waiting?: Waiting; settled?: true }

function terminal(packet: Publication): packet is TerminalPublication {
  return packet.response !== undefined
}

export function performPublication(
  packet: MemberPublication, effects: RunEffects, publish: (value: Publication) => void,
  park?: (value: MemberPublication, waiting: Waiting) => void,
): Work<SessionReceipt> | TerminalPublication | undefined {
  publish(packet)
  if (packet.waiting !== undefined) {
    if (!park) throw new Error("Missing team wait capability")
    park(packet, packet.waiting)
    return
  }
  if (!terminal(packet)) return nextSessionCommand(packet, effects)
  if (packet.detachedAround !== undefined) effects.publishDetached(packet.detachedAround)
  return packet
}

export function advanceRunSession(
  session: SessionRunPort, publication: Publication, effects: RunEffects,
): Publication | Promise<Publication> {
  return submitSession(session, nextSessionCommand(publication, effects))
}

export async function deliverSession(host: SessionDelivery): Promise<TerminalPublication> {
  for (;;) {
    const packet: Publication = host.pending instanceof Promise ? await host.pending : host.pending
    if ("eventAdmission" in packet) {
      // Only a delivery at the configured bound needs a reader receipt.
      await host.publish(packet)
      if (terminal(packet)) {
        if (packet.detachedAround !== undefined) host.effects.publishDetached(packet.detachedAround)
        return packet
      }
      if ("deliveryAbort" in packet) {
        const receipt = { stamp: host.effects.stamp(), ...packet.deliveryAbort as object }
        host.pending = host.session.abort(receipt)
      } else {
        host.pending = advanceRunSession(host.session, packet, host.effects)
      }
      continue
    }
    const output = performPublication(packet, host.effects, host.publish)
    if (output === undefined) throw new Error("Standalone session unexpectedly parked")
    if ("response" in output) return output
    host.pending = submitSession(host.session, output)
  }
}

/** Only adapter and user work can suspend a single session. Team ports also batch ready member commands. */
export function driveRunSession(
  session: SessionRunPort,
  input: SessionStart,
  effects: RunEffects,
  publish: (publication: Publication) => void,
  initial?: Publication,
): Promise<TerminalPublication> {
  return deliverSession({ kind: "session", session, effects, publish, pending: initial ?? session.start(input) })
}
