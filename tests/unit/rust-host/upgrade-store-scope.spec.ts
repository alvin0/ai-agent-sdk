import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createAgentRuntime, defineMemoryStore, validateCaptureReceipt, type MemoryScope,
} from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

function outcome(call: () => unknown) {
  try { return call() }
  catch (error) {
    if (!(error instanceof Error)) throw error
    return [Reflect.get(error, "code") ?? null, error.message]
  }
}

async function scenario(scope: MemoryScope) {
  const model = new Script([])
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  const calls: unknown[] = []
  let fresh = ""
  const keyOf = (key: string) => fresh ? key.replace(fresh, "<fresh>") : key
  const store = defineMemoryStore({ id: "db",
    load: async (key, options) => {
      options.logger.info("loading memory")
      calls.push(["load", keyOf(key), options.signal.aborted])
      return undefined
    },
    commit: async (input, options) => {
      calls.push(["commit", keyOf(input.key), input.expectedRevision, options.signal.aborted, input.snapshot.version])
      return { revision: "rev" }
    } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    const memory = { store, bindingId: "saved", scope, requirement: "required" as const }
    const options = { id: "a", instructions: "x", model: { provider: "p", id: "gpt-6-luna" } }
    const agent = runtime.agent({ ...options, memory })
    const session = agent.createSession({ conversationId: "id" })
    await session.run("go")
    const saved = session.snapshot()
    const resumed = agent.resumeSession(saved)
    await resumed.run("continue")
    await resumed.close()
    const missing = outcome(() => runtime.agent(options).resumeSession(saved).snapshot().memoryBindingId)
    const other = runtime.agent({ ...options, memory: { ...memory, bindingId: "other" } })
    const mismatch = outcome(() => other.resumeSession(saved).snapshot().memoryBindingId)
    session.reset()
    fresh = session.snapshot().conversationId
    await session.run("again")
    await session.close()
    return { calls, missing, mismatch, binding: saved.memoryBindingId, id: store.id,
      kind: store.kind, version: store.apiVersion, changed: fresh !== "id" }
  } finally { await runtime.close() }
}

async function timeout(required: boolean) {
  const model = new Script([])
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(model) } })
  let aborted = false, committed = false
  const store = defineMemoryStore({ id: "db",
    load: async (_, { signal }) => {
      await new Promise<void>(resolve => signal.addEventListener("abort", () => {
        aborted = true
        resolve()
      }, { once: true }))
      return undefined
    },
    commit: async () => { committed = true; return { revision: "one" } },
  })
  const runtime = await createAgentRuntime({ providers: [provider] })
  const agent = runtime.agent({ id: "a", instructions: "x", model: { provider: "p", id: "gpt-6-luna" },
    memory: { store, bindingId: "saved", scope: { kind: "conversation", namespace: "work" },
      requirement: required ? "required" : "best-effort" } })
  const session = agent.createSession({ runtimeLimits: { memoryOperationTimeoutMs: 20 } })
  try {
    await session.run("go")
    return { aborted, committed, failed: false }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { aborted, committed, failed: true }
  } finally {
    await session.close()
    await runtime.close()
  }
}

function receipts() {
  const base = { eventId: "e", status: "disabled", durable: false, boundary: "none" }
  return [base, { ...base, durable: true }, { ...base, eventId: "other" },
    { ...base, status: "rejected", reason: "capacity" }].map(value => outcome(() => validateCaptureReceipt(value, "e")))
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps the binding across resume and resolves the scope again after reset", async () => {
  const actual = {
    fixed: await scenario({ kind: "fixed", key: "team", sharedAcrossSessions: true }),
    conversation: await scenario({ kind: "conversation", namespace: "work" }),
    receipts: receipts(), required: await timeout(true), soft: await timeout(false),
  }
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "store_scope.json"), "utf8"))
  expect(actual).toEqual(expected)
})
