import { effectReceipt } from "./run-effect-binding.ts"
export { waitForHost, settlesWithin, executeSteps, stopSteps } from "./run-host-wait.ts"
import type { SessionDelivery, Delivery } from "./run-leases.ts"
import { deliverPublication } from "./run-delivery-policy.ts"
import { deliverSession } from "./run-session-delivery.ts"
import { nextSessionCommand } from "./run-publication.ts"
export { nextSessionCommand }
export { advanceRunSession, driveRunSession, performPublication, type Waiting,
  type MemberPublication } from "./run-session-delivery.ts"
import type { Publication, RunEffects, SessionRunPort, SessionStart, TerminalPublication } from "./run-commands.ts"
export type { Publication, RunEffects, SessionAbort, SessionCommand, SessionResume, SessionRunPort, SessionStart,
  TerminalPublication } from "./run-commands.ts"


// A pull pauses BEFORE the next host batch. The caller can abandon the
// iterator here, in which case only the abort publication will be drained.
export function executeHost(host: SessionDelivery): Promise<TerminalPublication>
export function executeHost(host: Delivery): Promise<Publication>
export function executeHost(
  host: Delivery | SessionDelivery,
): Promise<Publication> {
  if (host.kind === "session") return deliverSession(host)
  if (host.kind === "delivery") return deliverPublication(host)
  return deliverRun(host)
}

async function deliverRun(host: never) {
  return effectReceipt<never>("unknownHost", host)
}

/** Open the run observation synchronously before exposing the public stream handle. */
export function openRunObservation(session: SessionRunPort, input: SessionStart, effects: RunEffects): [
  SessionStart["reportTraceId"], Publication] {
  const Pending = Promise
  let packet = session.start(input)
  if (packet instanceof Pending) throw new Error("An observed session must open synchronously")
  while (packet.observationOpening === true) {
    const command = nextSessionCommand(packet, effects)
    if (command instanceof Pending || command.kind !== "resume") {
      throw new Error("The run observation cannot wait during stream admission")
    }
    packet = session.resume(command.input)
    if (packet instanceof Pending) throw new Error("An observed session must admit its receipt synchronously")
  }
  return [packet.observationTraceId ?? packet.rootCorrelation?.traceId ?? input.reportTraceId, packet]
}
