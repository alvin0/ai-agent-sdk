import { setImmediate } from "node:timers/promises"
import { createAgentRuntime, defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { ModelAdapter, type StreamChunk } from "@alvin0/ai-agent-sdk-core"

import { createObservability } from "@alvin0/ai-agent-sdk-core/observability"
import { fetchObservationExporter } from "@alvin0/ai-agent-sdk-observability-fetch"

class Script extends ModelAdapter {
  override async resolveModel(provider: string, id: string) {
    return { provider, id, name: id, inputModalities: ["text" as const], context: { contextWindow: 32000 } }
  }
  override async *stream(): AsyncGenerator<StreamChunk> {
    yield { type: "block-end", index: 0, block: { type: "text", text: "hi" } }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

const refs = new Map<string, WeakRef<object>[]>()

function track<T extends object>(key: string, value: T) {
  const entries = refs.get(key) ?? []
  entries.push(new WeakRef(value))
  refs.set(key, entries)
  return value
}

const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
async function closedSession() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script())
  const lifecycleHooks = { SessionEnd: [{ handler() {} }] }
  const session = track("session", agent("a").createSession({ registry, lifecycleHooks }))
  await session.run("hello")
  await session.close()
  const managed = track("team", createManagedAgentTeam({ registry,
    lead: agent("l"), workerTemplate: agent("w"), leadSessionOptions: { lifecycleHooks } }))
  await managed.dispose()
}
async function runtime(close: boolean) {
  const key = close ? "closed" : "dropped"
  const provider = track(key + " provider", defineModelProviderPlugin({
    id: "p", family: "fixture", displayName: "P", routes: ["p"],
    setup(host) { host.registerAdapter(track(key + " adapter", new Script())) },
  }))
  const r = track(key, await createAgentRuntime({ providers: [provider] }))
  if (close) await r.close()
}

async function shutdown() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script())
  const first = fetchObservationExporter({ endpoint: "https://example.test/log",
    fetch: async () => new Response(null, { status: 204 }) })
  const second = track("exporter", { ...first, id: "another", async shutdown() {} })
  const observation = createObservability({ exporters: [
    { requirement: "best-effort", boundary: "remote-acknowledged", exporter: first as never },
    { requirement: "best-effort", boundary: "remote-acknowledged", exporter: second as never },
  ] })
  await agent("a").createSession({ registry, observation }).run("hello")
  await observation.flush(new AbortController().signal)
  await observation.shutdown(new AbortController().signal)
}

async function sample(size: number) {
  for (let i = 0; i < size; i++) {
    const owner = await createAgentRuntime({ providers: [defineModelProviderPlugin({
      id: "p", family: "fixture", displayName: "P", routes: ["p"],
      setup(host) { host.registerAdapter(new Script()) },
    })] })
    const definition = owner.agent({ id: "a", instructions: "x", model: { provider: "p", id: "gpt-6-luna" } })
    await definition.createSession({}).run("hello")
    await owner.close()
  }
}
async function heap() {
  for (let turn = 0; turn < 6; turn++) {
    await setImmediate()
    global.gc!()
  }
  return process.memoryUsage().heapUsed
}
await sample(60)
const warm = await heap()
await sample(150)
const growth = ((await heap()) - warm) / 150 / 1024

for (let i = 0; i < 16; i++) {
  await shutdown()
  await closedSession()
  await runtime(true)
  await runtime(false)
}
for (let i = 0; i < 16; i++) {
  await setImmediate()
  global.gc!()
}
const live = [...refs].map(([key, entries]) => [key, entries.filter(ref => ref.deref()).length])
console.log(JSON.stringify({ growth, counts: Object.fromEntries(live) }))
