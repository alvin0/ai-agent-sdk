import { expect, it } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/define/definition.ts"
import { defineTool } from "../../../packages/core/src/agent/tool/definition.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/index.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

const format = {
  type: "json_schema",
  name: "audit",
  schema: { type: "object", properties: { verified: { type: "boolean" } }, required: ["verified"] },
} as const

it("retains the tool phase and requests one tools-off schema finalization", async () => {
  const calls: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      calls.push(input)
      if (calls.length === 1) {
        yield { type: "tool-call-delta", index: 0, id: ToolCallId("inspect-call"), name: "inspect", argumentsDelta: "{}" }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      const text = input.outputFormat?.type === "json_schema" ? '{"verified":true}' : "The inspection is complete."
      yield { type: "text-delta", index: 0, text }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "audit", provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
    instructions: "Verify the fixture.", outputFormat: format,
    tools: [defineTool({ name: "inspect", description: "Inspect the fixture.",
      parameters: { type: "object", properties: {} }, execute: () => ({ checked: true }) })],
  }).createSession({ registry })
  try {
    const response = await session.run("Verify the record.")
    expect(response.text).toBe('{"verified":true}')
    expect(response.outcome.reason.kind).toBe("completed")
    expect(calls.map(call => call.outputFormat?.type)).toEqual(["text", "text", "json_schema"])
    expect(calls.at(-1)?.tools?.map(tool => tool.name)).toEqual(["inspect"])
    expect(calls.at(-1)?.toolChoice).toBe("none")
    expect(calls.at(-1)?.messages.at(-1)?.source).toEqual({ kind: "app", producer: "structured-output-finalizer" })
  } finally {
    await session.close()
  }
})

it.each([
  { name: "accepts a valid value", text: '{"verified":true}', calls: false, rejects: false, expected: undefined },
  { name: "keeps a rejected value a model failure", text: '{"verified":false}', calls: false, rejects: true, expected: "MALFORMED_RESPONSE" },
  { name: "retains invalid tool precedence", text: '{"verified":false}', calls: true, rejects: true, expected: "INVALID_TOOL_CALL" },
  { name: "skips the callback for malformed JSON", text: 'invalid', calls: false, rejects: false, expected: "MALFORMED_RESPONSE" },
])("$name", async ({ text, calls, rejects, expected }) => {
  const values: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text, phase: "final-answer" }
      if (calls) {
        yield { type: "tool-call-delta", index: 1, id: ToolCallId("unexpected"), name: "not-registered", argumentsDelta: "{}" }
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "validator-audit", provider: "offline", model: "gpt-6-luna", mode: "basic", compaction: false,
    instructions: "Verify the fixture.", outputFormat: format,
  }).createSession({ registry })
  try {
    const response = await session.run("Verify the record.", {
      validateOutput(value) {
        values.push(value)
        if (rejects) throw new Error("Rejected result")
      },
    })
    expect(values).toEqual(text === "invalid" ? [] : [JSON.parse(text)])
    if (expected === undefined) {
      expect(response.outcome.reason.kind).toBe("completed")
      expect(response.text).toBe(text)
    } else {
      expect(response.outcome.reason).toMatchObject({ kind: "error", failure: { code: expected } })
    }
  } finally {
    await session.close()
  }
})
