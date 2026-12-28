import type { Delivery } from "./run-leases.ts"
import type { Publication } from "./run-commands.ts"
import { advanceRunSession } from "./run-session-delivery.ts"

export async function deliverPublication(host: Delivery) {
  for (;;) {
    const pending = host.pending
    const packet = typeof (pending as PromiseLike<Publication>).then === "function"
      ? await pending : pending as Publication
    const delivery = host.deliver?.(packet)
    if (delivery !== undefined) await delivery
    if (packet.turnExit || (host.pull && packet.turnPull)) return packet
    host.pending = advanceRunSession(host.session, packet, host.effects)
    if ("announced" in packet) await packet.announced
  }
}
