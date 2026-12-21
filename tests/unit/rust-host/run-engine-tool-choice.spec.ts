import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("starts in the structured final phase with an explicit no-tools choice", async () => {
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: '{"result":"verified"}' }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const execute = vi.fn(() => "unexpected")
  const tool = defineTool({ name: "inspect", description: "Inspect evidence.", parameters: { type: "object" }, execute })
  const outputFormat = {
    type: "json_schema" as const, name: "result", schema: {
      type: "object" as const, properties: { result: { type: "string" as const } }, required: ["result"],
    },
  }
  const session = defineAgent({
    id: "no-tools", provider: "offline", model: "gpt-6-luna", instructions: "Check.",
    compaction: false, tools: [tool], toolChoice: "none", outputFormat,
  }).createSession({ registry })
  try {
    const result = await session.run("Check.")
    expect(result.text).toBe('{"result":"verified"}')
    expect(requests).toHaveLength(1)
    expect(requests[0]).toMatchObject({ outputFormat, toolChoice: "none", tools: [{ name: "inspect" }] })
    expect(execute).not.toHaveBeenCalled()
  } finally {
    await session.close()
  }
})
