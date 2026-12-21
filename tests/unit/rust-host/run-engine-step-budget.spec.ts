import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each([false, true])("keeps a tools-off answer outside the work-step budget with empty first report %s", async empty => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      if (requests.length === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("verify-1"), name: "verify", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      if (!empty || requests.length > 2) yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  let calls = 0
  const session = defineAgent({
    id: "step-limit", mode: "basic", provider: "offline", model: "gpt-6-luna",
    maxTurns: 1, compaction: false, instructions: "Check the fixture.",
    tools: [defineTool({
      name: "verify", description: "Verify the record.", parameters: { type: "object" },
      execute: () => { calls++; return "Checked" },
    })],
  }).createSession({ registry })
  try {
    const stream = session.stream("Verify the record.")
    const steps: number[] = []
    for await (const event of stream) {
      if (event.type === "agent-start") expect(event.maxTurns).toBe(1)
      if (event.type === "step-start") steps.push(event.step)
    }
    const { text, outcome, report } = await stream.result
    expect(text).toBe("Checked.")
    expect(report.status).toBe("success")
    expect(outcome).toMatchObject({
      completed: false, steps: empty ? 3 : 2, toolCalls: 1,
      reason: { kind: "budget-exhausted", budget: "steps", forcedFinalAnswer: true },
    })
    expect(steps).toEqual(empty ? [1, 2, 3] : [1, 2])
    expect(calls).toBe(1)
    expect(requests.slice(1).every(request => request.toolChoice === "none" &&
      request.system?.includes("Tool use is now disabled."))).toBe(true)
    if (empty) expect(requests.at(-1)?.messages.at(-1)?.source).toEqual({
      kind: "app", producer: "forced-answer-empty",
    })
  } finally {
    await session.close()
  }
})
