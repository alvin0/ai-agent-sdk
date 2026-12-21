import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("recovers the threshold call without rerunning its tool body", async () => {
  const execute = vi.fn(() => "retained evidence")
  const registry = new ModelRegistry()
  let round = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      const id = ToolCallId("probe-" + ++round)
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id, name: "inspect", arguments: "{}",
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const tool = defineTool({ name: "inspect", description: "Inspect evidence.", parameters: { type: "object" }, execute })
  const session = defineAgent({
    id: "repeat-guard", provider: "offline", model: "gpt-6-luna", instructions: "Check.",
    compaction: false, tools: [tool],
  }).createSession({
    registry, runtimeLimits: { repeatToolLimit: 3, repeatToolWarningAt: 2, onExhausted: "stop" },
  })
  try {
    const result = await session.run("Check.")
    expect(result.outcome.reason).toMatchObject({
      kind: "budget-exhausted", budget: "repeated-tool-call", forcedFinalAnswer: false,
    })
    expect(execute).toHaveBeenCalledTimes(2)
    const results = session.history.entries().flatMap(({ event }) => event.kind === "tool-result" ? [event.result] : [])
    expect(results).toHaveLength(3)
    expect(results[2]).toMatchObject({ meta: { recovered: true, duplicateOfCallId: "probe-2" } })
  } finally {
    await session.close()
  }
})
