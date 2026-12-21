import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("reads the originally commissioned worker's result after its address is reused", async () => {
  const registry = new ModelRegistry()
  let allowRead!: () => void
  const readable = new Promise<void>(resolve => { allowRead = resolve })
  const pages: string[] = []
  const consumer: GenerateOptions[] = []
  const producer: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(
      request: GenerateOptions,
      context?: Parameters<ModelAdapter["stream"]>[1],
    ): AsyncGenerator<StreamChunk> {
      if (context?.agentId === "producer") {
        producer.push(request)
        yield { type: "block-end", index: 0, block: { type: "text", text: producer.length === 1 ? "a😀éend" : "Replacement" } }
      } else {
        consumer.push(request)
        const phase = consumer.length
        const output = request.messages.flatMap(message => message.content).filter(block => block.type === "tool-result")
        const previous = output.at(-1)
        if (previous !== undefined) pages.push(JSON.stringify(previous))
        if (phase <= 2) {
          await readable
          yield { type: "block-end", index: 0, block: {
            type: "tool-call", id: ToolCallId("page-" + phase), name: "read_dependency_result",
            arguments: JSON.stringify({ name: "producer", offset: phase === 1 ? 0 : 3 }),
          } }
          yield { type: "finish", reason: { kind: "tool-calls" } }
          return
        }
        yield { type: "block-end", index: 0, block: { type: "text", text: "Completed." } }
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const lead = defineAgent({ id: "lead", provider: "offline", model: "gpt-6-luna", instructions: "Verify.", compaction: false })
  const team = createManagedAgentTeam({ registry, lead, maxWorkers: 2, maxDependencyReportBytes: 5 })
  try {
    await team.spawn({ name: "producer", task: "Original work." })
    await team.awaitWorker("producer")
    await team.spawn({ name: "reader", task: "Read both pages.", dependsOn: ["producer"] })
    await vi.waitFor(() => expect(consumer).toHaveLength(1))
    expect(consumer[0]?.tools?.map(tool => tool.name)).toContain("read_dependency_result")
    expect(producer[0]?.tools?.map(tool => tool.name)).not.toContain("read_dependency_result")
    await team.closeWorker("producer")
    await team.spawn({ name: "producer", task: "Different work." })
    await team.awaitWorker("producer")
    allowRead()
    await expect(team.awaitWorker("reader")).resolves.toMatchObject({ text: "Completed." })
    expect(pages).toHaveLength(2)
    expect(pages[0]).toContain("a😀")
    expect(pages[1]).toContain("éend")
    expect(pages.join("")).not.toContain("Replacement")
  } finally {
    allowRead()
    await team.dispose()
  }
})
