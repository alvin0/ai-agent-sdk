import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("passes provider-native schemas through the normal registry in process and final requests", async () => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(input)
      yield { type: "text-delta", index: 0, text: requests.length === 1 ? "Checking." : '{"checked":true}' }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const native = { type: "native", name: "web-search" } as const
  const session = defineAgent({
    id: "native-schema", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false, nativeTools: [native],
    outputFormat: { type: "json_schema", name: "verified", schema: {
      type: "object", properties: { checked: { type: "boolean" } }, required: ["checked"],
    } },
  }).createSession({ registry })
  try {
    const result = await session.run("Check the fixture.")
    expect(result.text).toBe('{"checked":true}')
    expect(requests.map(request => ({
      tools: request.tools, choice: request.toolChoice, output: request.outputFormat?.type,
    }))).toEqual([
      { tools: [native], choice: undefined, output: "text" },
      { tools: [native], choice: "none", output: "json_schema" },
    ])
  } finally {
    await session.close()
  }
})
