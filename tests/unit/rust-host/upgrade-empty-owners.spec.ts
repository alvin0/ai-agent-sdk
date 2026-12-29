import { expect, it } from "vitest"
import { createUserMessage, defineAgent } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, History } from "@alvin0/ai-agent-sdk-core/agent"

it("preserves the empty history view, the first write and a detached empty checkpoint", () => {
  const history = new History()
  const before = history.entries()
  const snapshot = history.snapshot()
  const restored = History.fromSnapshot(snapshot)
  const message = createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text: "hi" }] })
  const facts = {
    empty: [before, history.messages(), history.surface()],
    generation: history.generation(), stable: before === history.entries(),
    frozen: [before, snapshot, snapshot.entries].map(Object.isFrozen),
  }
  const first = history.append({ kind: "user", message })
  expect({ facts, first: first.seq, generation: history.generation(), length: history.messages().length,
    saved: snapshot, restored: restored.entries() }).toMatchInlineSnapshot(`
      {
        "facts": {
          "empty": [
            [],
            [],
            [],
          ],
          "frozen": [
            true,
            true,
            true,
          ],
          "generation": 0,
          "stable": false,
        },
        "first": 1,
        "generation": 0,
        "length": 1,
        "restored": [],
        "saved": {
          "entries": [],
          "version": 1,
        },
      }
    `)
})

it("observes a caller's items method even before the first memory write", () => {
  let reads = 0
  class Tracked extends AgentMemory {
    override items() {
      reads++
      return super.items()
    }
  }
  const owner = new Tracked()
  const before = owner.snapshot()
  const record = owner.remember({ id: "fact", kind: "fact", content: "ready" })
  const after = owner.snapshot()
  expect({ before, reads, count: after.items.length, content: after.items[0]?.content,
    copy: after.items[0] !== record, frozen: [before, before.items, after, after.items].map(Object.isFrozen) })
    .toMatchInlineSnapshot(`
      {
        "before": {
          "items": [],
          "version": 1,
        },
        "content": "ready",
        "copy": true,
        "count": 1,
        "frozen": [
          true,
          true,
          true,
          true,
        ],
        "reads": 2,
      }
    `)
})

it("validates explicit history and memory limits before acquisition", () => {
  expect(() => new History({ maxEntries: 0 })).toThrowErrorMatchingInlineSnapshot(
    `[RangeError: history maxEntries must be a positive safe integer]`)
  expect(() => new AgentMemory([], { maxItems: 0 })).toThrowErrorMatchingInlineSnapshot(
    `[RangeError: agent memory maxItems must be a positive safe integer]`)
})

it("retains only frozen limits on a resolved definition", () => {
  const agent = defineAgent({ id: "guide", instructions: "Help.", provider: "mock", model: "gpt-6-luna",
    memory: { maxItems: 2 } })
  expect(Object.isFrozen(agent.memory)).toBe(true)
  expect(Reflect.set(agent.memory, "maxItems", 0)).toBe(false)
  expect(agent.memory.maxItems).toBe(2)
  expect(() => new AgentMemory([], { ...agent.memory, maxItems: 0 })).toThrow(RangeError)
})
