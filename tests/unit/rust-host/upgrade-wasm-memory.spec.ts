import { createRequire } from "node:module"
import { resolve } from "node:path"
import { expect, it } from "vitest"
import {
  createAgentRuntime, createUserMessage, defineAgent, ModelAdapter, ModelRegistry,
  type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, History, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { answer, batch, tool } from "./upgrade-fixture"

const model = "gpt-6-luna"
const route = { provider: "fixture", model }
const count = 200
const mib = 1024 * 1024

interface Memory { readonly buffer: { readonly byteLength: number } }

function linearMemory(): Memory | undefined {
  if (process.env.SDK_TEST_RUST_BACKEND !== "wasm") return undefined
  // The suite has already initialized this binding. Observe the same instance.
  const load = createRequire(import.meta.url)
  const binding = load(resolve("target/sdk-wasm/sdk.js")) as { initSync(): { memory: Memory } }
  const memory = binding.initSync().memory
  expect(memory.buffer.byteLength).toBeGreaterThan(0)
  return memory
}

class Model extends ModelAdapter {
  override async resolveModel(provider: string, id: string) {
    return { provider, id, name: id, context: { contextWindow: 3_000_000 } }
  }
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    const done = request.messages.some(message => message.content.some(block => block.type === "tool-result"))
    if (!done && request.tools?.some(item => item.name === "t")) yield* batch()
    else yield* answer()
  }
}

function definition(id: string, deep = false) {
  return defineAgent({ id, ...route, instructions: "Answer.", tools: [tool()],
    ...(deep ? { mode: "deep" as const } : {}) })
}

// Stay in the same turn so finalizers cannot clear the backlog between requests.
async function check(name: string, limit: number, run: () => Promise<unknown>, expected = "ok") {
  const memory = linearMemory()
  const before = memory?.buffer.byteLength ?? 0
  for (let i = 0; i < count; i++) expect(await run(), name).toBe(expected)
  if (memory) {
    const growth = memory.buffer.byteLength - before
    // The last allocation can reserve up to a quarter of the entire heap.
    const reserve = memory.buffer.byteLength >= 6 * mib ? memory.buffer.byteLength / 5 : 0
    expect(growth, name).toBeLessThan(limit * 1024 * count + reserve)
  }
}

function createRegistry() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["fixture"], new Model())
  return registry
}

it.each(["bare", "deep"])("bounds completed %s sessions", async name => {
  const registry = createRegistry()
  const agent = definition(name, name === "deep")
  await check(name, name === "bare" ? 3.5 : 6, async () => {
    const session = agent.createSession({ registry })
    try { return (await session.run("hello")).text } finally { await session.close() }
  })
}, 20_000)

it("bounds direct turns and keeps the caller's journal usable", async () => {
  const registry = createRegistry()
  let latest = new History()
  await check("direct", 11, async () => {
    const history = new History()
    const tools = new ToolRegistry()
    tools.register(tool())
    history.append({ kind: "user", message: createUserMessage({
      source: { kind: "user" }, content: [{ type: "text", text: "hello" }],
    }) })
    let reason: string | undefined
    for await (const event of runTurn({ registry, history, tools, config: route })) {
      if (event.type === "turn-end") reason = event.outcome.reason.kind
    }
    latest = history
    return reason
  }, "completed")
  expect(latest.messages().at(-1)?.content[0]).toMatchObject({ type: "text", text: "ok" })
}, 20_000)

it("bounds repeated requests in one open session", async () => {
  const registry = createRegistry()
  const agent = defineAgent({ id: "ongoing", ...route, instructions: "Answer." })
  const ongoing = agent.createSession({ registry })
  try {
    await check("open", 14, async () => (await ongoing.run("hello")).text)
  } finally { await ongoing.close() }
}, 20_000)

it("bounds disposed teams after worker settlement", async () => {
  const registry = createRegistry()
  const lead = definition("lead"), workerTemplate = definition("worker")
  await check("team", 30, async () => {
    const team = createManagedAgentTeam({ registry, lead, workerTemplate, progressUpdates: false })
    try {
      await team.spawn({ name: "one", task: "Read." })
      await team.whenQuiet()
      return team.workers()[0]?.result?.text
    } finally { await team.dispose() }
  })
}, 20_000)

it("bounds sessions served by a shared runtime", async () => {
  const provider = defineModelProviderPlugin({
    id: "fixture", family: "fixture", displayName: "Fixture", routes: ["fixture"],
    setup(host) { host.registerAdapter(new Model()) },
  })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    await check("runtime", 16, async () => {
      const agent = runtime.agent({ id: "a", instructions: "Answer.", model: { provider: "fixture", id: model } })
      return (await agent.createSession({}).run("hello")).text
    })
  } finally { await runtime.close() }
}, 20_000)

it("grows linear memory in batches while sessions stay open", async () => {
  const registry = createRegistry()
  const memory = linearMemory()
  const agent = defineAgent({ id: "open", ...route, instructions: "Answer." })
  const open = []
  const sizes = new Set<number>()
  const input = "x".repeat(1344 * 1024)
  try {
    for (let i = 0; i < 52; i++) {
      const session = agent.createSession({ registry })
      open.push(session)
      expect((await session.run(input)).text).toBe("ok")
      if (memory) sizes.add(memory.buffer.byteLength)
    }
    if (memory) {
      expect(memory.buffer.byteLength).toBeGreaterThan(64 * mib)
      expect(sizes.size).toBeLessThan(22)
      expect([...sizes].filter(bytes => bytes > 64 * mib).length).toBeLessThan(10)
    }
    expect((await open[0]!.run("again")).text).toBe("ok")
  } finally {
    for (const session of open) await session.close()
  }
}, 20_000)
