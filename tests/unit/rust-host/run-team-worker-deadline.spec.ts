import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("classifies an expired owned worker deadline and returns the retained partial answer", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Kept evidence." }
      const { signal } = input
      if (signal === undefined) throw new Error("A worker must have a cancellation signal")
      if (!signal.aborted) {
        await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), { once: true }))
      }
    }
  }())
  const lead = defineAgent({
    id: "deadline-lead", provider: "offline", model: "gpt-6-luna", instructions: "Inspect.",
    compaction: false,
  })
  const team = createManagedAgentTeam({
    lead, registry, collaboration: false, progressUpdates: false, workerTimeoutMs: 100,
  })
  try {
    await team.spawn({ name: "deadline-worker", task: "Inspect." })
    await team.awaitWorker("deadline-worker")
    expect(team.workers()).toMatchObject([{
      status: "failed",
      error: expect.stringContaining("100ms deadline"),
      result: { succeeded: false, text: "Kept evidence." },
    }])
  } finally {
    await team.dispose()
  }
})
