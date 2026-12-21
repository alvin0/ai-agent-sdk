import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("records repeat and cycle warnings in the owned turn before the next model request", async () => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(input)
      if (requests.length <= 3) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId(`verify-${requests.length}`), name: "verify", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "loop-advice", mode: "basic", provider: "offline", model: "gpt-6-luna", compaction: false,
    instructions: "Check the record.",
    tools: [defineTool({
      name: "verify", description: "Verify the record.", parameters: { type: "object" }, execute: () => "Checked",
    })],
  }).createSession({ registry })
  try {
    const result = await session.run("Check the record.")
    expect(result.outcome.steps).toBe(4)
    expect(result.outcome.toolCalls).toBe(3)
    const afterTwo = requests[2]?.messages.at(-1)
    const afterThree = requests[3]?.messages.at(-1)
    expect(afterTwo?.source).toEqual({ kind: "app", producer: "tool-loop-cycle-guard" })
    expect(afterThree?.source).toEqual({ kind: "app", producer: "tool-loop-repeat-guard" })
  } finally {
    await session.close()
  }
})
