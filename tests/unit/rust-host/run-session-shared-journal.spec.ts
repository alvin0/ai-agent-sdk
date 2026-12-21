import { expect, it } from "vitest"
import { createTextMessage, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, History } from "@alvin0/ai-agent-sdk-core/agent"

it("preserves public row identity while two sessions admit changes to their shared Rust journal", async () => {
  const history = new History()
  const initial = history.append({ kind: "user", message: createTextMessage("First journal row.") })
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: "Updated." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const definition = defineAgent({
    id: "shared-journal", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Update the journal.", compaction: false,
  })
  const first = definition.createSession({ registry, history })
  const second = definition.createSession({ registry, history })
  try {
    await first.run("First run.")
    const next = history.append({ kind: "user", message: createTextMessage("Between runs.") })
    await second.run("Second run.")
    await first.run("Third run.")
    expect(first.history).toBe(history)
    expect(second.history).toBe(history)
    expect(history.entries()[0]).toBe(initial)
    expect(history.entries().find(row => row.seq === next.seq)).toBe(next)
    expect(requests[2]?.messages.map(message => message.content[0])).toContainEqual({
      type: "text", text: "Second run.",
    })
    expect(requests[2]?.messages.map(message => message.content[0])).toContainEqual({
      type: "text", text: "Between runs.",
    })
    expect(first.snapshot().history).toEqual(second.snapshot().history)
  } finally {
    await Promise.all([first.close(), second.close()])
  }
})
