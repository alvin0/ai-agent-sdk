import type { NestedToolResult } from "../../agent/tool/nested.ts"
import { observationReceipts } from "./run-observation-effects.ts"
import { performChild, type ChildEffect } from "./run-child.ts"
import type { ProgramBinding, ProgramCapabilities, ProgramPublication } from "./run-program-port.ts"
import { awaitChild } from "./run-child-wait.ts"

interface Port {
  id: number
  binding: ProgramBinding
  capabilities: ProgramCapabilities
  publication?: ProgramPublication
  observeWait(waiting: boolean): void
  generation(name: string): object
  freezePacket(result: NestedToolResult): NestedToolResult
}

type Observation = NonNullable<ProgramPublication["observation"]>
type Packet =
  | { kind: "streamed"; notification?: "hold"; output: Packet }
  | { kind: "observed"; forgetSpans: number[]; output: Packet }
  | { kind: "observe"; forgetSpans?: number[]; observations: Parameters<Observation["dispatch"]>[0] }
  | { kind: "step"; step: { child: number; ticket: number; effect: ChildEffect } }
  | { kind: "completed"; retained?: string; result: NestedToolResult }
  | { kind: "rejected"; ok: false; code: string; message: string }
  | { kind: "fatal" | "toolFailed"; error: number }

function publish(publication: ProgramPublication | undefined, packet: Packet) {
  while (packet.kind === "streamed" || packet.kind === "observed") {
    if (packet.kind === "streamed") publication?.notifyStream?.(packet.notification)
    else for (const span of packet.forgetSpans) publication?.observation?.forgetSpan(span)
    packet = packet.output
  }
  return packet
}

function finish(port: Port, name: string, packet: Exclude<Packet,
  { kind: "observe" | "step" | "observed" | "streamed" }>) {
  switch (packet.kind) {
    case "completed":
      if (packet.retained !== undefined) port.capabilities.retained.set(packet.retained, name)
      return port.freezePacket(packet.result)
    case "rejected": return Object.freeze({ ok: packet.ok, code: packet.code, message: packet.message })
    case "toolFailed": return Object.freeze(port.capabilities.childFailure(packet.error))
    case "fatal": throw port.capabilities.error(packet.error)
  }
}

function observe(publication: ProgramPublication | undefined, packet: Extract<Packet, { kind: "observe" }>) {
  const observer = publication?.observation
  if (observer === undefined) throw new Error("Missing program observation capability")
  for (const span of packet.forgetSpans ?? []) observer.forgetSpan(span)
  return observer.dispatch(packet.observations)
}

/** Run inline until the selected callback actually suspends. Each ticket belongs to exactly one receipt. */
export async function deliverChild(source: object, name: string, initial: unknown): Promise<NestedToolResult> {
  const port = source as Port
  const { capabilities, publication } = port
  let next = initial as Packet
  for (;;) {
    const packet = publish(publication, next)
    if (packet.kind === "observe") {
      const replies = observe(publication, packet)
      // Capture JSON methods and the binding receiver before awaiting the observation.
      next = JSON.parse(port.binding.observeProgramChild(port.id, JSON.stringify({
        observation: observationReceipts(replies instanceof Promise ? await replies : replies),
        stamp: publication?.stamp(),
      }))) as Packet
    } else if (packet.kind === "step") {
      const { child, ticket, effect } = packet.step
      const result = performChild(effect, capabilities, port.observeWait)
      const completion = result instanceof Promise
        ? await awaitChild(capabilities.state, name, effect.kind, result) : result
      next = JSON.parse(port.binding.resumeProgramChild(port.id, JSON.stringify({
        child, ticket, completion, ...port.generation(name), at: Date.now(),
      }), publication === undefined ? undefined : JSON.stringify(publication.stamp()))) as Packet
    } else return finish(port, name, packet)
  }
}
