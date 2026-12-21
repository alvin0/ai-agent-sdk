import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("applies the retained tool-result byte limit after user result review", async () => {
  const registry = new ModelRegistry()
  const model: GenerateOptions[] = []
  const inspected: boolean[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      model.push(options)
      if (model.length === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("record"), name: "report", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "retained-tool", mode: "basic", provider: "offline", model: "gpt-6-luna", compaction: false,
    instructions: "Check the record.",
    tools: [defineTool({
      name: "report", description: "Read the record.", parameters: { type: "object" },
      execute: () => "short result",
    })],
  }).createSession({
    registry, runtimeLimits: { maxToolResultBytes: 250 },
    interceptors: [{
      name: "expand",
      async after() {
        return { kind: "replace", content: [{ type: "text", text: "é".repeat(125) }] }
      },
    }],
    hooks: { afterToolBatch(calls) { inspected.push(...calls.map(call => call.isError)) } },
  })
  try {
    const result = await session.run("Read it.")
    expect(result.text).toBe("Checked.")
    expect(inspected).toEqual([true])
    const output = session.history.entries().find(row => row.event.kind === "tool-result")
    expect(output?.event).toMatchObject({
      result: { isError: true, error: {
        code: "INVALID_TOOL_RESULT", message: "tool result exceeds the 250-byte retention limit",
      } },
    })
    expect(JSON.stringify(model[1]?.messages)).not.toContain("é".repeat(125))
  } finally {
    await session.close()
  }
})
