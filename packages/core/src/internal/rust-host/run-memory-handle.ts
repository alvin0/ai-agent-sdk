import type { AgentMemory } from "../../agent/memory/memory.ts"
import type { SessionMemoryPort } from "./run-ports.ts"

/** The Rust store of each application memory, without extending its life. */
export const memoryHandles = new WeakMap<AgentMemory, SessionMemoryPort>()
