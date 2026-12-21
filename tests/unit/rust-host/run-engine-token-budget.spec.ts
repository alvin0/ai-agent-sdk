import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each([99, 100, 101])("checks cumulative usage before dispatching tools at %i tokens", async tokens => {
  let modelCalls = 0
  let toolCalls = 0
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (++modelCalls === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("read-fixture"), name: "read_fixture", arguments: "{}",
        } }
        yield { type: "usage", usage: { inputTokens: tokens - 1, outputTokens: 1, totalTokens: tokens } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "usage", usage: { inputTokens: 0, outputTokens: 1, totalTokens: 1 } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const session = defineAgent({
    id: "token-ceiling", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false,
    tools: [defineTool({
      name: "read_fixture", description: "Reads the fixture.", parameters: { type: "object" },
      execute: () => { toolCalls++; return "Read." },
    })],
  }).createSession({ registry, runtimeLimits: { maxTotalTokens: 100 } })
  try {
    const result = await session.run("Check the fixture.")
    expect(result.outcome.reason).toMatchObject(tokens === 99
      ? { kind: "completed" }
      : { kind: "budget-exhausted", budget: "tokens", forcedFinalAnswer: false })
    expect(modelCalls).toBe(tokens === 99 ? 2 : 1)
    expect(toolCalls).toBe(tokens === 99 ? 1 : 0)
    const tool = session.history.entries().find(row => row.event.kind === "tool-result")?.event
    expect(tool?.kind).toBe("tool-result")
    if (tokens >= 100) expect(tool).toMatchObject({ result: { meta: { declined: true, reason: "tokens" } } })
  } finally {
    await session.close()
  }
})
