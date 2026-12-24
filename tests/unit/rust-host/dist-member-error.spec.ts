import { expect, it } from "vitest"

it("reports shipped catalog and parser diagnostics through tool preparation", async () => {
  const { prepareToolCall } = await import("../../../packages/core/dist/agent.js")
  const prepare = (get: unknown) => prepareToolCall({
    catalog: { get } as never, signal: new AbortController().signal, position: { turn: 1, step: 1 },
    call: { callId: "call" as never, toolName: "read", rawArguments: "{}" },
  })
  const error = (() => {
    try { return prepare(42) } catch (cause) { return cause }
  })()
  expect(error).toBeInstanceOf(TypeError)
  // The published files have short local names, as before the migration.
  expect(String(error)).toMatch(/^TypeError: \w+\.get is not a function$/)
  const result = prepare(() => ({ name: "read", parameters: {}, description: "Read", execute: () => 1, parse: 42 }))
  const message = result.argumentFailure?.error.message
  expect(message).toMatch(/^invalid arguments: \w+\.parse is not a function$/)
  console.log("catalog.get", String(error), "tool.parse", message)
})

it("reports the shipped around hook diagnostic through the agent packet", async () => {
  const core = await import("../../../packages/core/dist/index.js")
  const agent = await import("../../../packages/core/dist/agent.js")
  const registry = new core.ModelRegistry()
  let called = false
  registry.registerAdapter(["fixture"], new class extends core.ModelAdapter {
    override async *stream(): AsyncGenerator<import("../../../packages/core/dist/index.js").StreamChunk> {
      if (called) {
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      called = true
      yield { type: "block-end", index: 0, block: { type: "tool-call", id: core.ToolCallId("one"), name: "read", arguments: "{}" } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const session = agent.defineAgent({
    id: "reader", provider: "fixture", model: "gpt-6-luna", mode: "basic", compaction: false, instructions: "Read",
    tools: [agent.defineTool({ name: "read", description: "Read", parameters: {}, execute: () => 1 })],
  }).createSession({ registry, interceptors: [{ name: "bad", around: {} as never }] })
  try {
    // The call fails, and the model reads the diagnostic in the next step.
    await session.run("Read")
    const reply = session.history.messages().flatMap(message => message.content)
      .find(block => block.type === "tool-result")
    console.log("hook.call", JSON.stringify(reply?.content))
    expect(reply).toMatchObject({
      isError: true, content: [{ type: "text", text: "[TOOL_FAILED] hook.call is not a function" }],
    })
  } finally { await session.close() }
})
