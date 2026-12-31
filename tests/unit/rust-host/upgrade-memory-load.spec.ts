import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime, defineMemoryStore } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

const stamp = "2026-12-31T10:00:00.000Z"
const raw = { id: "fact", content: "  Uses pnpm.\n", kind: "fact" as const, createdAt: stamp, updatedAt: stamp }

function failure(error: unknown) {
  if (!(error instanceof Error)) throw error
  const code: unknown = Reflect.get(error, "code") ?? null
  if (code === "MEMORY_BINDING_INVALID") return { code, message: error.message }
  return { name: error.name, code, message: error.message }
}

async function loaded(items: (typeof raw)[], required = true, short = false) {
  const model = new Script([])
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const commits: (string | null)[] = []
  const store = defineMemoryStore({ id: "store",
    load: async () => ({ revision: "one", snapshot: { version: 1, items } }),
    commit: async input => {
      commits.push(input.snapshot.items.find(item => item.id === raw.id)?.content.slice(0, 24) ?? null)
      return { revision: "two" }
    } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    const memory = { store, bindingId: "saved", scope: { kind: "conversation", namespace: "work" },
      requirement: required ? "required" as const : "best-effort" as const, ...(short ? { maxItems: 2 } : {}) } as const
    const agent = runtime.agent({ id: "a", instructions: "x", model: { provider: "p", id: "gpt-6-luna" }, memory })
    const session = agent.createSession({ conversationId: "id" })
    try {
      const result = await session.run("go")
      const injected = JSON.stringify(model.requests).includes("Uses pnpm.")
      return { text: result.text, injected, commits }
    } finally { await session.close() }
  } catch (error) { return failure(error) }
  finally { await runtime.close() }
}

async function sample() {
  const inherited = Object.create({ ...raw, get content() { return raw.content } }) as typeof raw
  const bad = { ...raw, id: "bad id" }
  const limit = Array.from({ length: 1025 }, (_, i) => ({ ...raw, id: String(i) }))
  const rows = [raw, { ...raw, id: "two" }, { ...raw, id: "three" }]
  return {
    literal: await loaded([raw]), document: await loaded([inherited]), invalid: await loaded([bad]),
    disabled: await loaded([bad], false), time: await loaded([{ ...raw, updatedAt: "2026-12-31T10:00:00Z" }]),
    empty: await loaded([{ ...raw, content: " \t\n" }]),
    tooLong: await loaded([{ ...raw, content: "x".repeat(65537) }]),
    limit: await loaded(limit), soft: await loaded(limit, false),
    items: await loaded(rows, false, true), strict: await loaded(rows, true, true),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("loads application memory records and enforces the persisted snapshot limits", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "memory_load.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
