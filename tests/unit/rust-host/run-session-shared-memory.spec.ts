import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { AgentMemory, defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("keeps the caller's memory identity, contents, and generated sequence across owned sessions", async () => {
  const memory = new AgentMemory([], { maxItems: 8 })
  const removed = memory.remember({ kind: "fact", content: "Temporary evidence." })
  expect(memory.forget(removed.id)).toBe(true)
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const definition = defineAgent({
    id: "shared-memory", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the current evidence.", compaction: false,
  })
  const left = definition.createSession({ registry, memory })
  const right = definition.createSession({ registry, memory })
  try {
    await left.run("Inspect the first request.")
    const retained = memory.remember({ kind: "fact", content: "Retained evidence from the caller." })
    expect(retained.id).toBe("memory-2")
    await right.run("Inspect the second request.")
    expect(left.memory).toBe(memory)
    expect(right.memory).toBe(memory)
    expect(right.memory.items().find(item => item.id === retained.id)).toBe(retained)
    expect(JSON.stringify(requests[1]?.messages)).toContain("Retained evidence from the caller.")
    await left.close()
    memory.remember({ kind: "fact", content: "Still live after closing one session." })
    expect(left.snapshot().memory).toEqual(right.snapshot().memory)
  } finally {
    await Promise.all([left.close(), right.close()])
  }
})
