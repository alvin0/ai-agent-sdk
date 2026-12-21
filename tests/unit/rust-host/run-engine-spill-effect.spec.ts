import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each([
  { fails: false, reviewed: false }, { fails: true, reviewed: false }, { fails: false, reviewed: true },
])("returns the ordered tool result when a save fails=$fails and is reviewed=$reviewed", async ({ fails, reviewed }) => {
  const save = vi.fn(async () => {
    if (fails) throw new Error("Store unavailable")
    return { locator: "spill:checked", retrieval: "Use the supplied locator.", bytes: 256 }
  })
  const registry = new ModelRegistry()
  let calls = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      expect(input.tools?.map(tool => tool.name)).toContain("read_tool_output")
      if (calls++ === 0) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("payload-1"), name: "payload", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        expect(save).toHaveBeenCalledTimes(1)
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const payload = "x".repeat(256)
  const body = reviewed ? "PRIVATE/FIXTURE:" + payload : payload
  const tool = defineTool({
    name: "payload", description: "Read the fixture.", parameters: { type: "object" }, maxOutputTokens: 12,
    execute: () => body,
  })
  const session = defineAgent({
    id: "owned-tool-spill", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the fixture.", tools: [tool], compaction: false,
  }).createSession({
    registry, spillStore: { save, read: () => undefined, search: () => undefined },
    ...(reviewed ? { interceptors: [{ name: "redact", after: async () => ({
      kind: "replace" as const, content: [{ type: "text" as const, text: payload }],
    }) }] } : {}),
    runtimeLimits: { maxToolResultTokens: 20 },
  })
  try {
    expect(await session.run("Check.")).toMatchObject({ text: "Checked." })
    expect(save).toHaveBeenCalledWith(payload, { toolName: "payload", callId: "payload-1" })
    const event = session.history.entries().find(row => row.event.kind === "tool-result")?.event
    expect(event).toMatchObject({ kind: "tool-result", result: { isError: false, meta: fails
      ? { outputTruncated: { estimatedTokens: 64, budget: 12 } }
      : { outputSpilled: { locator: "spill:checked", bytes: 256, estimatedTokens: 64 } },
    } })
    if (event?.kind === "tool-result" && event.result.isError === false) {
      expect(event.result.value).toBe(reviewed ? undefined : payload)
    }
    expect(JSON.stringify(event)).not.toContain("PRIVATE/FIXTURE")
  } finally {
    await session.close()
  }
})
