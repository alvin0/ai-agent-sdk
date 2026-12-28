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
