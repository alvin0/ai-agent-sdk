import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each(["force-final-answer", "stop", "continue"] as const)("applies the %s dispatch policy before starting parallel tools", async policy => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  const dispatched: string[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      if (requests.length === 1) {
        for (let index = 0; index < 2; index++) {
          yield { type: "block-end", index, block: {
            type: "tool-call", id: ToolCallId(`verify-${index}`), name: "verify", arguments: "{}",
          } }
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "tool-budget", mode: "basic", provider: "offline", model: "gpt-6-luna",
    maxToolCalls: 1, compaction: false, instructions: "Check both records.",
    tools: [defineTool({
      name: "verify", description: "Verify a record.", parameters: { type: "object" },
      isConcurrencySafe: () => true,
      async execute(_, position) {
        dispatched.push(position.callId)
        return "Checked"
      },
    })],
  }).createSession({ registry, runtimeLimits: { onExhausted: policy } })
  try {
    const stream = session.stream("Verify the records.")
    const declined: string[] = []
    for await (const event of stream) {
      if (event.type === "tool-result" && event.declined) {
        declined.push(event.call.callId)
        expect(event.result.meta).toEqual({ declined: true, reason: "tool-calls" })
      }
    }
    const result = await stream.result
    expect(dispatched).toEqual(policy === "continue" ? ["verify-0", "verify-1"] : ["verify-0"])
    expect(declined).toEqual(policy === "continue" ? [] : ["verify-1"])
    expect(result.report.status).toBe("success")
    if (policy === "continue") {
      expect(result.outcome.reason).toEqual({ kind: "completed" })
      expect(requests.at(-1)?.messages.at(-1)?.source).toEqual({
        kind: "app", producer: "tool-loop-budget-guard",
      })
    } else {
      expect(result.outcome.reason).toEqual({
        kind: "budget-exhausted", budget: "tool-calls", forcedFinalAnswer: policy !== "stop",
      })
    }
    expect(requests).toHaveLength(policy === "stop" ? 1 : 2)
    expect(requests[1]?.toolChoice).toBe(policy === "force-final-answer" ? "none" : undefined)
  } finally {
    await session.close()
  }
})
