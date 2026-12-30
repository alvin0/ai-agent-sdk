import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createUserMessage, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { ContextCompactor, History, resolveCompactionConfig } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, fail, Script } from "./upgrade-fixture"

function user(text: string) {
  return createUserMessage({ source: { kind: "user" }, content: [{ type: "text", text }] })
}

const overflow = "CONTEXT_WINDOW_EXCEEDED"

function open(auto: boolean, faulty = false) {
  const registry = new ModelRegistry()
  const replies = [answer("First."), answer("Second."), answer("Third.")]
  if (auto) replies.unshift(fail(false, "SERVER", "unavailable"))
  const model = new Script(replies)
  registry.registerAdapter(["p"], model)
  const history = new History()
  function add() {
    for (const text of ["remember this ".repeat(200), "again ".repeat(120), "keep me"]) {
      history.append({ kind: "user", message: user(text) })
    }
  }
  add()
  const policy = resolveCompactionConfig({ auto, maxInputTokens: 500, retainTokens: 10,
    maxOverflowRetries: 1, compactionRetries: 0, teardownTimeoutMs: 20 })
  const compactor = new ContextCompactor({
    registry, config: () => ({ provider: "p", model: "gpt-6-luna" }),
    policy, history: () => history, pinnedMessages: () => [user("pin")],
    system: () => "Keep constraints.", tools: () => [],
  })
  const events: unknown[] = []
  const signal = new AbortController().signal
  async function emit(event: object) {
    const copy = { ...event } as Record<string, unknown>
    delete copy.compactionId
    events.push(copy)
    if (faulty && events.length === 1) throw new Error("observer failed")
    if (faulty) await new Promise<void>(() => {})
  }
  const inspect = () => [model.requests.length, history.entries().length, history.surface().map(node => node.seq)]
  async function before(step: number) {
    await compactor.beforeStep({
      signal, emit, turn: 1, step, messages: history.messages(), snapshot: history.snapshot(),
    })
    return inspect()
  }
  async function error(turn: number, code: string, aborted = false) {
    const result = await compactor.onRequestError({ signal: aborted ? AbortSignal.abort() : signal, emit,
      turn, step: 1, failure: { code, message: "failure" }, consecutiveFailures: 1, retries: 0,
      snapshot: history.snapshot() })
    return [result ?? null, ...inspect()]
  }
  return { events, before, error, add }
}

async function exercise() {
  const a = open(true)
  const steps = []
  for (const step of [1, 2, 3, 4]) steps.push(await a.before(step))
  const b = open(false)
  const decisions = [await b.before(1), await b.error(1, "SERVER"), await b.error(1, overflow, true),
    await b.error(1, overflow)]
  b.add()
  decisions.push(await b.error(1, overflow), await b.error(2, overflow))
  return { steps, pressure: a.events, decisions, recovery: b.events }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "pressure.json"), "utf8"))

it("respects pressure failure cooldown and per-turn overflow recovery limits", async () => {
  expect(await exercise()).toEqual(expected)
})

it("keeps a successful checkpoint if one observer rejects and the next never settles", async () => {
  const c = open(false, true)
  expect(await c.error(1, overflow)).toEqual(["retry", 1, 7, [6, 3]])
  expect(c.events).toHaveLength(2)
})
