import { memoryHandles } from "./run-memory-handle.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { SessionMemoryPort } from "./run-ports.ts"
import { parseFrozen } from "./freeze-packet.ts"
import { AgentMemory, type AgentMemoryItem } from "../../agent/memory/memory.ts"
import { runStamp } from "./run-engine-model.ts"

export type { SessionMemoryPort } from "./run-ports.ts"

export function linkedMemory(port: SessionMemoryPort, closed: () => AgentMemory | undefined,
  memory?: AgentMemory, initialItems?: readonly AgentMemoryItem[]): AgentMemory {
  return effectReceipt("linkedMemory",
    { port, closed, memory, initialItems, host: { AgentMemory, parseFrozen, runStamp } })
}

const memoryMethods = [
  "render", "items", "captureOriginalObjective", "rewriteCapturedObjective", "remember", "forget", "snapshot",
] as const

export function callerMemory(owner: unknown) {
  return owner instanceof AgentMemory && memoryMethods.some(key => owner[key] !== AgentMemory.prototype[key])
}

type MemoryHandle = new (packet: string) => SessionMemoryPort

/** Replace an unmodified, writable record store with one shared handle. A caller override stays live. */
export function sharedMemory(memory: AgentMemory, Handle: MemoryHandle) {
  if (callerMemory(memory)) return { callerMemory: memory }
  const existing = memoryHandles.get(memory)
  if (existing) return existing
  const descriptor = Object.getOwnPropertyDescriptor(memory, "records")
  if (!descriptor?.writable) return
  const records = descriptor.value as { snapshot?(details: boolean): { config?: object } } | undefined
  if (typeof records?.snapshot !== "function") return
  const receipt = records.snapshot(true)
  if (receipt.config === undefined) return
  const handle = new Handle(JSON.stringify({ at: runStamp().at, ...receipt }))
  linkedMemory(handle, () => undefined, memory, memory.items())
  memoryHandles.set(memory, handle)
  return handle
}
