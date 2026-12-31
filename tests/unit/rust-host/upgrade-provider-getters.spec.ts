import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime, createTextMessage, type ModelAdapter } from "@alvin0/ai-agent-sdk-core"
import { openAiAdapter, openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import {
  copilotAdapter, copilotPlugin, memoryCopilotCredentialStore,
} from "@alvin0/ai-agent-sdk-provider-copilot"
import { frames } from "./upgrade-stream-pipeline-fixture"

const id = "gpt-6-luna"

class Card {
  get id() { return id }
  get api() { return "responses" as const }
  get contextWindow() { return 44444 }
}
class Editor {
  get editorVersion() { return "fixture/0.1" }
  get editorPluginVersion() { return "test/2" }
}

function simulate(events: unknown[], label: string): typeof globalThis.fetch {
  return async (input, init) => {
    const url = new URL(String(input))
    if (url.pathname.endsWith("/token")) {
      events.push([label, "exchange"])
      return Response.json({ token: "fixture", expires_at: 2_200_000_000 })
    }
    const headers = new Headers(init?.headers)
    const route = url.pathname.endsWith("/responses") ? "responses" : "chat"
    const selected = ["editor-version", "editor-plugin-version", "authorization", "x-tenant"]
    events.push([label, route, ...selected.map(key => headers.get(key))])
    return new Response(frames(route).join(""), { headers: { "content-type": "text/event-stream" } })
  }
}

function copilot(fetch: typeof globalThis.fetch) {
  return { models: [{ id }], editorHeaders: new Editor(), fetch,
    responsesModelPrefixes: new Set(["gpt-6"]) as unknown as string[],
    authStore: memoryCopilotCredentialStore({
      version: 1, clientId: "offline", github: { token: "offline", scope: "read:user" },
    }) }
}

async function setup(provider: "openai" | "copilot", iterable: boolean) {
  const events: unknown[] = []
  const before = simulate(events, "before")
  const routes = iterable ? new Set([provider]) as unknown as string[] : [provider]
  const open = { apiKey: "old", fetch: before, routes, headers: { "x-tenant": "old" } }
  const pilot = { ...copilot(before), routes }
  const plugin = provider === "openai" ? openAiPlugin(open) : copilotPlugin(pilot)
  open.apiKey = "renewed"
  open.headers = { "x-tenant": "new" }
  open.fetch = pilot.fetch = simulate(events, "installed")
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Answer.", model: { provider, id }, compaction: false })
    const session = agent.createSession({ memory: false })
    try { return { text: (await session.run("hello")).text, events } }
    finally { await session.close() }
  } finally { await runtime.close() }
}

async function direct(provider: "openai" | "copilot") {
  const events: unknown[] = []
  const fetch = simulate(events, "adapter")
  const model: ModelAdapter = provider === "copilot" ? copilotAdapter(copilot(fetch))
    : openAiAdapter({ apiKey: "fixture", fetch, models: [new Card()] })
  const messages = [createTextMessage("hello")]
  const call = await model.prepareCall(provider, id)
  for await (const _ of call.stream({ provider, model: id, messages })) { /* drain */ }
  return events
}

async function mixedModels() {
  const reads: string[] = []
  const adapter = openAiAdapter({
    get apiKey() { reads.push("credential"); return "offline" },
    get models() {
      reads.push("catalog")
      return [
        { get id() { reads.push("first"); return "a" }, api: "responses" as const },
        { get id() { reads.push("second"); return "b" }, api: "chat-completions" as const },
      ]
    },
    fetch: () => { throw new Error("unexpected network") },
  })
  const before = [...reads]
  const ids = (await adapter.listModels("offline")).map(row => row.id)
  return { before, ids, after: reads }
}

async function preparedReads() {
  const reads: string[] = [], events: unknown[] = []
  const options = new Proxy({
    authStore: copilot(simulate(events, "init")).authStore, models: [{ id }],
    requestTimeoutMs: 1000, maxResponseBytes: 4096, allowInsecureHttp: false, fetch: simulate(events, "bound"),
  }, {
    get(target, key, receiver) {
      reads.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  const adapter = copilotAdapter(options)
  const before = [...reads]
  options.fetch = () => { throw new Error("late fetch mutation") }
  options.models = [{ id: "late" }]
  await adapter.prepareCall("copilot", id)
  await adapter.prepareCall("copilot", id)
  return { before, after: reads.slice(before.length), events }
}


async function sample() {
  return { open: await setup("openai", false), pilot: await setup("copilot", false),
    routes: await setup("openai", true), prefixes: await setup("copilot", true),
    model: await direct("openai"), editor: await direct("copilot"), mixed: await mixedModels(),
    prepared: await preparedReads() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("uses the installed transport, inherited options and iterable routes", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "provider_getters.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
