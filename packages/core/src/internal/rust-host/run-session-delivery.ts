import type { SessionDelivery } from "./run-leases.ts"
import type {
  Publication, RunEffects, SessionReceipt, SessionRunPort, SessionStart, TerminalPublication,
} from "./run-commands.ts"
import { sessionWriter } from "./run-session-receipts.ts"
import { leavePublication, nextSessionCommand } from "./run-publication.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { executionHost } from "./run-engine-tools.ts"

type Work<T> = T | Promise<T>

// One wave per ready member. Never await an unrelated member inside the
// batch, or issue a second command before its consumer accepts the first.
export interface Waiting {
  route: "persist" | "cancel" | "dismiss" | "listen"
  dismissal?: { cancellation: number; targets: number[] }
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
  leavePublication(packet, effects)
  return packet
}

export function advanceRunSession(
  session: SessionRunPort, publication: Publication, effects: RunEffects,
): Publication | Promise<Publication> {
  return sessionWriter(session)(nextSessionCommand(publication, effects))
}

/** The reader has received the delivery: the run ends, or its next work starts. */
function admitted(packet: Publication, host: SessionDelivery): TerminalPublication | undefined {
  if (terminal(packet)) {
    leavePublication(packet, host.effects)
    return packet
  }
  host.pending = "deliveryAbort" in packet
    ? host.session.abort({ stamp: host.effects.stamp(), ...packet.deliveryAbort as object })
    : advanceRunSession(host.session, packet, host.effects)
  return undefined
}

export async function deliverSession(host: SessionDelivery): Promise<TerminalPublication> {
  const submit = sessionWriter(host.session)
  for (;;) {
    try {
      const packet: Publication = host.pending instanceof Promise ? await host.pending : host.pending
      if ("eventAdmission" in packet) {
        // Only a delivery at the configured bound needs a reader receipt.
        await host.publish(packet)
        const ended = admitted(packet, host)
        if (ended) return ended
        continue
      }
      const output = performPublication(packet, host.effects, host.publish)
      if (output === undefined) throw new Error("Standalone session unexpectedly parked")
      if ("response" in output) return output
      host.pending = submit(output)
    } catch (error) {
      // An exchange that breaks midway leaves the engine with an open run.
      host.pending = effectReceipt("recoverSession", host, error, executionHost)
    }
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
  effects.attachRead?.(session.body)
  return deliverSession({ kind: "session", session, effects, publish, pending: initial ?? session.start(input) })
}
