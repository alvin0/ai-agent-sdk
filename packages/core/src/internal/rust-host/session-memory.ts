import type { AgentMemory, AgentMemoryConfig, AgentMemoryConfigInput, AgentMemorySeed,
  AgentMemorySnapshot } from "../../agent/memory/memory.ts"
import type { MemoryLimits } from "../../agent/memory/memory-capacity.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { createMemoryRecords, type MemoryRecords } from "./memory-records.ts"

export interface MemoryBinding { limits: MemoryLimits; owner: AgentMemory }

const validated = new WeakSet<object>()

export function memoryConfiguration(input: AgentMemoryConfigInput | undefined) {
  const config = requireRustRuntime().coreJsGlue("memoryRecords", ["config", input]) as AgentMemoryConfig
  if (Object.isFrozen(config)) validated.add(config)
  return config
}

type Store = MemoryRecords & { rebind(memory: AgentMemory): void }

class EmptyMemory implements MemoryRecords {
  private current?: Store

  constructor(private owner: AgentMemory, private readonly limits: MemoryLimits) {}

  private open() {
    return this.current ??= createMemoryRecords({ limits: this.limits, owner: this.owner }) as Store
  }

  rebind(owner: AgentMemory) {
    this.owner = owner
    this.current?.rebind(owner)
  }
  store(seed: AgentMemorySeed) { return this.open().store(seed) }
  restore(snapshot: AgentMemorySnapshot) { this.open().restore(snapshot) }
  forget(id: string) { return this.open().forget(id) }
  items() { return this.current?.items() ?? Object.freeze([]) }
  capture(...args: Parameters<MemoryRecords["capture"]>) { return this.open().capture(...args) }
  rewrite(...args: Parameters<MemoryRecords["rewrite"]>) { this.open().rewrite(...args) }
  render(maxChars?: number) { return this.open().render(maxChars) }

  snapshot(transfer?: boolean): AgentMemorySnapshot {
    if (transfer) return Reflect.apply(this.open().snapshot, this.current, [true])
    if (this.current) return this.current.snapshot()
    const items = this.owner.items().map(item => Object.freeze(structuredClone(item)))
    return Object.freeze({ version: 1, items: Object.freeze(items) })
  }
}

export function initializeMemory(owner: AgentMemory, seed: readonly AgentMemorySeed[], input: Partial<MemoryLimits>) {
  const { maxItems, maxItemChars, maxStoredChars } = validated.has(input) ? input as MemoryLimits
    : requireRustRuntime().coreJsGlue("memoryRecords", ["limits", input]) as MemoryLimits
  const limits = Object.freeze({ maxItems, maxItemChars, maxStoredChars })
  Object.assign(owner, { records: new EmptyMemory(owner, limits) })
  for (const item of seed) owner.remember(item)
}
