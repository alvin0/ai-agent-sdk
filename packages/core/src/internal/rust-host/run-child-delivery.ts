import { observationReceipts } from "./run-observation-effects.ts"
import { performChild } from "./run-child.ts"
import { materializeChild, type ChildHost } from "./run-program-port.ts"

// Each tag comes from the Rust child. Resume its ticket with the exact
// callback result, keeping the synchronous path free of extra await points.
export async function deliverChild(host: ChildHost) {
  for (;;) {
    const { packet, capabilities, publication, binding, id } = host
    if (packet.kind === "completed" || packet.kind === "rejected" || packet.kind === "fatal" || packet.kind === "toolFailed") {
      return materializeChild(packet, host)
    }
    try {
      switch (packet.kind) {
        case "retireAround":
          capabilities.releaseAround()
          host.packet = packet.output
          break
        case "streamed":
          publication?.notifyStream?.()
          host.packet = packet.output
          break
        case "observed":
          for (const span of packet.forgetSpans) publication?.observation?.forgetSpan(span)
          host.packet = packet.output
          break
        case "observe": {
          const observer = publication?.observation
          if (observer === undefined) throw new Error("Missing program observation capability")
          for (const span of packet.forgetSpans ?? []) observer.forgetSpan(span)
          const replies = observer.dispatch(packet.observations)
          host.packet = JSON.parse(binding.observeProgramChild(id, JSON.stringify({
            observation: observationReceipts(replies instanceof Promise ? await replies : replies),
            stamp: publication?.stamp(),
          })))
          break
        }
        case "step": {
          const { child, ticket, effect } = packet.step
          const pending = performChild(effect, capabilities, host.observeWait)
          const completion = pending instanceof Promise ? await pending : pending
          host.packet = JSON.parse(binding.resumeProgramChild(id, JSON.stringify({
            child, ticket, completion, ...host.generation(host.name), at: Date.now(),
          }), publication === undefined ? undefined : JSON.stringify(publication.stamp())))
          break
        }
      }
    } catch (error) {
      capabilities.releaseAround()
      throw error
    }
  }
}
