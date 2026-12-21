import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { SessionMemoryPort } from "./run-ports.ts"
import { parseFrozen } from "./freeze-packet.ts"
import { AgentMemory, type AgentMemoryItem, type AgentMemorySeed, type AgentMemorySnapshot } from "../../agent/memory/memory.ts"
import type { UserMessage } from "../../message/index.ts"
import type { MemoryRecords } from "./memory-records.ts"
import { runStamp } from "./run-engine-model.ts"

export type { SessionMemoryPort } from "./run-ports.ts"

export function linkedMemory(
  port: SessionMemoryPort,
  closed: () => AgentMemory | undefined,
  memory: AgentMemory = Object.create(AgentMemory.prototype) as AgentMemory,
  initialItems: readonly AgentMemoryItem[] = [],
): AgentMemory {
  let published = new Map(initialItems.map(item => [item.id, item]))
  const publish = (item: AgentMemoryItem) => {
    published.set(item.id, item)
    return item
  }
  const snapshot = () => {
    const detached = closed()
    return detached === undefined ? parseFrozen<AgentMemorySnapshot>(port.memorySnapshot()) : detached.snapshot()
  }
  const items = () => {
    const items = requireRustRuntime().coreJsGlue("publishedMemory", [snapshot().items, published]) as readonly AgentMemoryItem[]
    published = new Map(items.map(item => [item.id, item]))
    return Object.freeze(items)
  }
  const records = {
    store: (seed: AgentMemorySeed) => {
      const detached = closed()
      const item = detached === undefined
        ? parseFrozen<AgentMemoryItem>(port.memoryRemember(JSON.stringify({ seed, stamp: runStamp() })))
        : detached.remember(seed)
      return item == null ? item : publish(item)
    },
    forget: (id: string) => {
      const detached = closed()
      const removed = detached === undefined ? port.memoryForget(id) : detached.forget(id)
      if (removed) published.delete(id)
      return removed
    },
    items,
    snapshot,
    capture: (message: UserMessage) => {
      const detached = closed()
      const item = detached !== undefined
        ? detached.captureOriginalObjective(message)
        : parseFrozen<AgentMemoryItem | null>(port.memoryCapture(JSON.stringify({ message, stamp: runStamp() })))
      return item == null ? undefined : publish(item)
    },
    rewrite: (originals: readonly UserMessage[], rewritten: UserMessage) => {
      const detached = closed()
      if (detached !== undefined) detached.rewriteCapturedObjective(originals, rewritten)
      else port.memoryRewrite(JSON.stringify({ originals, rewritten, stamp: runStamp() }))
    },
    render: (maxChars: number) => {
      const detached = closed()
      return detached === undefined ? parseFrozen<string>(port.memoryRender(maxChars)) : detached.render(maxChars)
    },
  } satisfies Omit<MemoryRecords, "restore">
  return Object.assign(memory, { records })
}
