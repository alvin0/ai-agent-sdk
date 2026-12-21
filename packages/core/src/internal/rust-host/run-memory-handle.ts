import { AgentMemory } from "../../agent/memory/memory.ts"
import { linkedMemory, type SessionMemoryPort } from "./run-engine-memory.ts"
import { runStamp } from "./run-engine-model.ts"

export type MemoryHandle = new (config: string) => SessionMemoryPort

const handles = new WeakMap<AgentMemory, SessionMemoryPort>()

export function sharedRunMemory(memory: AgentMemory, create: MemoryHandle): SessionMemoryPort | undefined {
  const existing = handles.get(memory)
  if (existing !== undefined) return existing
  const descriptor = Object.getOwnPropertyDescriptor(memory, "records")
  if (Object.getPrototypeOf(memory) !== AgentMemory.prototype || descriptor?.writable !== true) return undefined
  const records = descriptor.value as { snapshot?(includeStorage: true): { config?: object } }
  if (typeof records?.snapshot !== "function") return undefined
  const receipt = records.snapshot(true)
  if (receipt.config === undefined) return undefined
  const handle = new create(JSON.stringify({ at: runStamp().at, ...receipt }))
  linkedMemory(handle, () => undefined, memory, memory.items())
  handles.set(memory, handle)
  return handle
}
