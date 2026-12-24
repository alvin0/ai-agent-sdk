import type { Message } from "../../message/index.ts"
import type { ModelRegistry } from "../../runtime/registry.ts"
import type { Publication } from "./run-host-executor.ts"
import { registeredRunEngineAdapter } from "./run-engine-registry.ts"
import { sourcePackets } from "./encoded-run-history.ts"

const adapterMarker = Symbol.for("@alvin0/ai-agent-sdk/provider-http-history-packet")

// Capture the optional boolean data slot without invoking an accessor.
// Start owns the missing-marker default and projection selection.
export function historyPacketMarker(registry: ModelRegistry, provider: string): boolean | undefined {
  const adapter = registeredRunEngineAdapter(registry, provider)
  if (adapter === undefined) return undefined
  const prototype = Object.getPrototypeOf(adapter) as object | null
  const marker: unknown = prototype === null ? undefined : Object.getOwnPropertyDescriptor(
    prototype, adapterMarker)?.value
  return typeof marker === "boolean" ? marker : undefined
}

export function decodeRunPublication(packet: string): Publication {
  if (packet.startsWith("~")) {
    // Rust emits only finite numbers. In this private envelope an overflowing
    // numeric token refers to the one lossless string before the newline.
    const split = packet.indexOf("\n", 1)
    const body = JSON.parse(packet.slice(1, split)) as string
    return JSON.parse(packet.slice(split + 1), (_, value: unknown) => value === Infinity ? body : value) as Publication
  }
  if (!packet.startsWith("!")) return JSON.parse(packet) as Publication
  const separator = packet.indexOf("\n", 1)
  // Publication::encode emits this envelope only for the singleton effect
  // selected by model_messages. The sideband owns its entire messages field.
  const result = JSON.parse(packet.slice(1, separator)) as Publication
  const effect = result.step.effects[0] as { messages: Message[] }
  const encoded = packet.slice(separator + 1)
  const messages = JSON.parse(encoded) as Message[]
  sourcePackets.set(messages, encoded)
  effect.messages = messages
  return result
}
