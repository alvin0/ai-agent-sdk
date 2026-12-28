import { describe, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, createAgentRuntime, defineAgent, defineMemoryStore, type GenerateOptions,
  type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { ToolRegistry, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import type { ComposableRuntimeProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { renderCodeModeTypes } from "@alvin0/ai-agent-sdk-code-mode"
import { createSdkMcpHandler } from "@alvin0/ai-agent-sdk-mcp/server"
import { anthropicAdapter } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiAdapter, geminiEmbeddingPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import { openAiAdapter } from "@alvin0/ai-agent-sdk-provider-openai"

// Behaviour of 0.1.19 that applications can depend on. A comparison of the two versions found each case.
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
const half = String.fromCharCode(0xd83c), otherHalf = String.fromCharCode(0xdf24)
const question = { id: "m", role: "user", content: [{ type: "text", text: "hi" }], source: { kind: "user" } }

class Answers extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(options)
    yield { type: "text-delta", index: 0, text: `answer ${String(this.requests.length)}` }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

function plugin(): ComposableRuntimeProviderPlugin {
  return { kind: "model-provider-plugin", apiVersion: 1, id: "offline", displayName: "Offline", routes: ["offline"],
    defaultModel: { provider: "offline", id: "model" },
    setup(registry) { registry.registerAdapter(["offline"], new Answers()) } }
}

describe("saved sessions", () => {
  it("keeps the memory binding of a session that is resumed and saved again without a run", async () => {
    const store = defineMemoryStore({ id: "rows", load: async () => undefined,
      commit: async () => ({ revision: "r" }) })
    const runtime = await createAgentRuntime({ providers: [plugin()] })
    const agent = runtime.agent({ id: "a", instructions: "x",
      memory: { store, bindingId: "tenant", scope: { kind: "conversation", namespace: "n" },
        requirement: "required" } })
    const session = agent.createSession({ conversationId: "c" })
    await session.run("hello")
    let saved = session.snapshot()
    for (let round = 0; round < 3; round += 1) {
      expect(saved.memoryBindingId).toBe("tenant")
      saved = agent.resumeSession(JSON.parse(JSON.stringify(saved)) as typeof saved).snapshot()
    }
    await runtime.close()
  })

  it("names every message with a UUID, also the ones that a compaction writes", async () => {
    const registry = new ModelRegistry(), model = new Answers()
    registry.registerAdapter(["offline"], model)
    const agent = defineAgent({ id: "a", provider: "offline", model: "model", instructions: "x" })
    const session = agent.createSession({ registry })
    await session.run("start " + "long text ".repeat(400))
    await session.run("second")
    await session.compact()
    await session.run("after")
    const ids: string[] = []
    JSON.stringify([session.snapshot(), model.requests], (key, value: unknown) => {
      const message = value as { role?: unknown; id?: unknown } | null
      if (typeof message === "object" && typeof message?.role === "string") ids.push(String(message.id))
      return key === "signal" ? undefined : value
    })
    expect(ids.length).toBeGreaterThan(8)
    expect(ids.filter(id => !uuid.test(id))).toEqual([])
  })
})

describe("requests of the provider packages", () => {
  const adapters = { anthropic: anthropicAdapter, gemini: geminiAdapter, openai: openAiAdapter }
  type Name = keyof typeof adapters
  async function call(name: Name, fetch: typeof globalThis.fetch, options: object = {}) {
    const chunks: StreamChunk[] = []
    let error: unknown
    try {
      const request = { provider: name, model: "m", messages: [question], ...options } as unknown as GenerateOptions
      for await (const chunk of adapters[name]({ apiKey: "key", fetch }).stream(request)) chunks.push(chunk)
    } catch (thrown) { error = thrown }
    return { chunks, error }
  }

  it.each(["anthropic", "gemini", "openai"] as const)("%s sends a tool whose text ends inside an emoji", async name => {
    const bodies: string[] = []
    await call(name, async (_url, init) => {
      bodies.push(typeof init?.body === "string" ? init.body : new TextDecoder().decode(init?.body as Uint8Array))
      return new Response("no", { status: 400 })
    }, { tools: [{ name: "find", description: "cut" + half, parameters: { type: "object", description: half } }] })
    expect(bodies).toHaveLength(1)
    expect(bodies[0]).toContain(JSON.stringify("cut" + half))
  })

  it.each([
    ["anthropic", [{ type: "message_start", message: {} },
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: half } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: otherHalf } },
      { type: "content_block_stop", index: 0 }, { type: "message_stop" }]],
    ["gemini", [{ event_type: "step.start", index: 0, step: { type: "model_output" } },
      { event_type: "step.delta", index: 0, delta: { type: "text", text: half } },
      { event_type: "step.delta", index: 0, delta: { type: "text", text: otherHalf } },
      { event_type: "step.stop", index: 0 },
      { event_type: "interaction.completed", interaction: { status: "completed" } }]],
    ["openai", [{ type: "response.output_item.added", item: { id: "i", type: "message" } },
      { type: "response.output_text.delta", item_id: "i", delta: half },
      { type: "response.output_text.delta", item_id: "i", delta: otherHalf },
      { type: "response.completed", response: {} }]],
  ] as const)("%s streams an emoji that the server splits in two", async (name, frames) => {
    const body = frames.map(frame => `data: ${JSON.stringify(frame)}\n\n`).join("")
    const { chunks, error } = await call(name, async () =>
      new Response(body, { headers: { "content-type": "text/event-stream" } }))
    expect(error).toBeUndefined()
    const deltas = chunks.flatMap(chunk => chunk.type === "text-delta" ? [chunk.text] : [])
    expect(deltas).toEqual([half, otherHalf])
  })

  it.each(["anthropic", "gemini", "openai"] as const)("%s keeps the error of the attempt as the cause", async name => {
    const refused = Object.assign(new TypeError("fetch failed"), { cause: { code: "ECONNREFUSED" } })
    const failures = [
      { error: (await call(name, async () => { throw refused })).error, code: "TRANSPORT", cause: refused },
      { error: (await call(name, async () => new Response("busy", { status: 503 }))).error, code: "SERVER" },
    ]
    for (const { error, code, cause } of failures) {
      const attempt = (error as Error).cause as Error
      expect(error).toMatchObject({ code })
      expect(attempt).toMatchObject({ code, message: (error as Error).message })
      if (cause !== undefined) expect(attempt.cause).toBe(cause)
    }
  })

  it("gemini embeds a text that ends inside an emoji", async () => {
    const bodies: string[] = []
    const fetch: typeof globalThis.fetch = async (_url, init) => {
      bodies.push(typeof init?.body === "string" ? init.body : new TextDecoder().decode(init?.body as Uint8Array))
      return Response.json({ embeddings: [{ values: [1, 0] }] })
    }
    const runtime = await createAgentRuntime({ providers: [geminiEmbeddingPlugin({ apiKey: "key", id: "g", fetch })] })
    const { embedding } = await runtime.embeddingModel({ provider: "g", model: "m" }).embed({ value: "cut" + half,
      purpose: "retrieval-query" })
    await runtime.close()
    expect([...embedding]).toEqual([1, 0])
    expect(bodies).toHaveLength(1)
    expect(bodies[0]).toContain(JSON.stringify("cut" + half))
  })
})

describe("tools", () => {
  it("declares a code mode tool whose schema ends inside an emoji", () => {
    const text = renderCodeModeTypes([{ name: "find", description: "cut" + half,
      parameters: { type: "object", properties: { key: { enum: ["a" + half] } }, required: ["key"] },
      output: "unknown" }])
    expect(text).toContain("cut" + half)
    expect(text).toContain(JSON.stringify("a" + half))
  })

  it.each([["NaN", Number.NaN], ["an undefined member", { a: undefined }], ["a bigint", 1n]])(
    "an MCP server reports a tool that returns %s", async (_name, value) => {
      const tools = new ToolRegistry()
      tools.register(defineTool({ name: "odd", description: "odd", parameters: { type: "object" },
        execute: async () => value as never }))
      const handler = createSdkMcpHandler({ name: "s", version: "1", tools })
      const reply = await handler.fetch(new Request("https://mcp.example/mcp", { method: "POST",
        headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call",
          params: { name: "odd", arguments: {} } }) }))
      const text = await reply.text()
      await handler.close()
      expect(text).toContain("returned a value that is not lossless JSON")
      expect(text).toContain("INVALID_TOOL_RESULT")
    })
})
