import { expect, it } from "vitest"
import {
  defineAgent, ModelAdapter, ModelRegistry, withRetry, type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { ContextCompactor, History, resolveCompactionConfig } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, round, say, sleep, Script } from "./upgrade-fixture"

class Counted extends ModelAdapter {
  reads = 0
  returns = 0
  before?: (read: number) => void
  constructor(readonly chunks: object[], readonly block?: number) { super() }
  override stream(_request: GenerateOptions): AsyncIterable<StreamChunk> {
    const model = this
    return {
      [Symbol.asyncIterator]() {
        let offset = 0
        return {
          async next(): Promise<IteratorResult<StreamChunk>> {
            model.reads++
            model.before?.(model.reads)
            if (model.reads === model.block) await new Promise<never>(() => {})
            const value = model.chunks[offset++] as StreamChunk
            return value ? { done: false, value } : { done: true, value: undefined }
          },
          async return() {
            model.returns++
            return { done: true as const, value: undefined }
          },
        }
      },
    }
  }
}

const start = { type: "block-start", index: 0, blockType: "text" }
const delta = { type: "text-delta", index: 0, text: "a" }
const end = { type: "block-end", index: 0, block: say("a") }

function session(adapter: ModelAdapter, runtimeLimits: object = {}) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], adapter)
  const agent = defineAgent({ id: "small", instructions: "Brief", provider: "p", model: "test" })
  return agent.createSession({ registry, runtimeLimits })
}

async function collect(adapter: Counted, limits?: object) {
  const client = session(adapter, limits)
  try {
    const { outcome, text } = await client.run("one")
    const { reason } = outcome
    return { reads: adapter.reads, returns: adapter.returns, text, reason }
  } finally { await client.close() }
}

const cases = [
  ["unknown", [start, delta, { type: "new-delta" }], {}],
  ["wrong index", [start, { ...delta, index: -1 }], {}],
  ["no start", [delta], {}],
  ["after end", [start, delta, end, delta], {}],
  ["bytes", [start, delta, delta], { maxModelResponseBytes: 82 }],
  ["events", [start, delta, delta], { maxModelStreamEvents: 2 }],
] as const

it("stops at the same adapter read for invalid chunks and model limits", async () => {
  const results = []
  for (const [name, prefix, limits] of cases) {
    const adapter = new Counted([...prefix, ...round([say("a")])])
    results.push([name, await collect(adapter, limits)])
  }
  const invalid = "model adapter emitted an invalid stream chunk: "
  const error = (reads: number, text: string, message: string, code = "INVALID_MODEL_STREAM") => ({
    reads, returns: 1, text, reason: { kind: "error", failure: { code, message } },
  })
  const ok = (reads: number) => ({ reads, returns: 0, text: "a", reason: { kind: "completed" } })
  const limit = (reads: number, text: string, bound: string) =>
    error(reads, text, `model response exceeds the ${bound} limit`, "MODEL_RESPONSE_TOO_LARGE")
  expect(results).toEqual([
    ["unknown", error(3, "a", invalid + "unknown chunk type 'new-delta'")],
    ["wrong index", error(2, "", invalid + "chunk index must be a non-negative safe integer")],
    ["no start", ok(5)],
    ["after end", ok(8)],
    ["bytes", limit(2, "", "82-byte")],
    ["events", limit(3, "a", "2-event")],
  ])
})

it.each([1, 3])("bounds a blocked iterator on read %i", async block => {
  const adapter = new Counted([start, delta, ...round([say("a")])], block)
  const output = await collect(adapter, { modelIdleTimeoutMs: 60, teardownTimeoutMs: 20 })
  expect(output.reads).toBe(block)
  expect(output.returns).toBe(0)
  expect(output.reason).toMatchObject({ kind: "error", failure: { code: "MODEL_TEARDOWN_TIMEOUT" } })
})

it("notifies a provider retry before a step-start abort", async () => {
  const order: string[] = []
  const control = new AbortController()
  class Failing extends Script {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "finish", reason: { kind: "error", failure: { code: "SERVER", message: "retry" } } }
    }
  }
  const client = session(withRetry(new Failing([]), {
    policy: { mode: "normal", maxRetries: 1, retryableCodes: ["SERVER"],
      backoff: { initialDelayMs: 1, maxDelayMs: 1 } },
    random: () => 0,
    onRetry() { order.push("retry") },
  }))
  try {
    const run = client.run("one", {
      signal: control.signal,
      onEvent(event) {
        if (event.type !== "step-start") return
        order.push("stop")
        control.abort(Error("halt"))
      },
    })
    await expect(run).rejects.toMatchObject({ report: { modelCalls: [{ error: { code: "ABORTED" } }] } })
    expect(order).toEqual(["retry", "stop"])
  } finally { await client.close() }
})

it("aborts between adapter reads and drains the outstanding read only", async () => {
  const control = new AbortController()
  const adapter = new Counted(answer())
  adapter.before = read => { if (read === 2) control.abort(Error("paused")) }
  const client = session(adapter)
  try {
    await expect(client.run("one", { signal: control.signal })).rejects.toThrow()
    await sleep(5)
    expect([adapter.reads, adapter.returns]).toMatchInlineSnapshot(`
      [
        2,
        1,
      ]
    `)
  } finally { await client.close() }
})

it("refuses close between chunks without taking an extra item", async () => {
  const adapter = new Counted(answer())
  const client = session(adapter)
  let closed: Promise<unknown> | undefined
  adapter.before = n => {
    if (n === 2) closed = client.close().catch((error: Error) => error.message)
  }
  try {
    const response = await client.run("one")
    expect(await closed).toBe("cannot close an agent session while a run is active")
    expect([response.text, adapter.reads, adapter.returns]).toEqual(["ok", 6, 0])
  } finally { await client.close() }
})

it("captures a listener added by the adapter only on its next invocation", async () => {
  const adapter = new Counted(answer())
  const client = session(adapter)
  const events: string[] = []
  const invocation: { onEvent?: (e: { type: string }) => void } = {}
  adapter.before = n => {
    if (n === 2) invocation.onEvent = event => { events.push(event.type) }
  }
  try {
    await client.run("one", invocation)
    expect(events).toEqual([])
    await client.run("two", invocation)
    expect(events.filter(kind => kind === "text-delta")).toHaveLength(1)
    expect([adapter.reads, adapter.returns]).toEqual([12, 0])
  } finally { await client.close() }
})

it("times out before the first output even if the adapter ignores cancellation", async () => {
  const adapter = new Counted([start, delta, end], 2)
  const result = await collect(adapter, { modelTimeoutMs: 120, modelIdleTimeoutMs: 1000, teardownTimeoutMs: 20 })
  expect([result.reads, result.returns]).toEqual([2, 0])
  expect(result.reason).toMatchObject({ kind: "error", failure: { code: "MODEL_TEARDOWN_TIMEOUT" } })
})

it.each(["run", "stream"])("preserves the turn-start cancellation point after pressure checks with %s", async how => {
  const adapter = new Counted(answer())
  const client = session(adapter)
  try {
    await client.run("first")
    await client.run("second")
    const controller = new AbortController()
    const events: string[] = []
    const onEvent = ({ type }: { type: string }) => {
      events.push(type)
      if (type === "turn-start") queueMicrotask(() => controller.abort(Error("mine")))
    }
    const { signal } = controller
    if (how === "stream") {
      const handle = client.stream("third", { signal })
      const failed = expect(handle.result).rejects.toThrow("mine")
      try { for await (const event of handle) onEvent(event) } catch (error) { expect(error).toBeInstanceOf(Error) }
      await failed
    } else await expect(client.run("third", { signal, onEvent })).rejects.toThrow("mine")
    expect(events.slice(events.indexOf("turn-start"))).toEqual(["turn-start", "span-end", "turn-end", "agent-end"])
    expect([adapter.reads, adapter.returns]).toEqual([12, 0])
  } finally { await client.close() }
})

const long = "Many words for a small input window. ".repeat(320)
const small = { maxInputTokens: 1000, retainTokens: 20, auto: true }

function histories() {
  const model = new Script([])
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const agent = defineAgent({ id: "small", instructions: "Brief", provider: "p", model: "test",
    compaction: small })
  return { agent, registry, model }
}

it.each(["restore", "share"])("rechecks pressure after a %s with old usage", async mode => {
  const { registry, agent, model } = histories()
  const history = new History()
  const writer = agent.createSession({ registry, history })
  const seen: string[] = []
  const handler = (value: string) => () => { seen.push(value) }
  const lifecycleHooks = { PreCompact: [{ handler: handler("pre") }], PostCompact: [{ handler: handler("post") }] }
  let reader = agent.createSession({ registry, history, lifecycleHooks })
  try {
    await reader.run("one")
    await reader.run("two")
    await writer.run(long)
    if (mode === "restore") {
      await reader.close()
      reader = agent.resumeSession({ registry, lifecycleHooks, snapshot: writer.snapshot() })
    }
    await reader.run("short")
    expect(seen).toEqual(["pre"])
    expect(model.requests).toHaveLength(6)
  } finally { await reader.close(); await writer.close() }
})

it("checks a manual checkpoint below pressure and calls the session hooks", async () => {
  const { registry } = histories()
  const agent = defineAgent({ id: "manual", provider: "p", model: "test", instructions: "Test",
    compaction: { ...small, maxInputTokens: 100000 } })
  const seen: string[] = []
  const pre = () => { seen.push("pre") }
  const post = () => { seen.push("post") }
  const client = agent.createSession({ registry,
    lifecycleHooks: { PreCompact: [{ handler: pre }], PostCompact: [{ handler: post }] } })
  try {
    await client.run(long)
    await client.run("tail")
    expect(seen).toEqual([])
    await client.compact()
    expect(seen).toEqual(["pre", "post"])
  } finally { await client.close() }
})

it("reads current suppliers of an application compactor with no known model window", async () => {
  const { agent, registry } = histories()
  const client = agent.createSession({ registry })
  const model = new Counted(answer())
  const direct = new ModelRegistry()
  direct.registerAdapter(["p"], model)
  const history = client.history
  const calls: string[] = []
  const compactor = new ContextCompactor({
    registry: direct, policy: resolveCompactionConfig({ auto: true }),
    config() { calls.push("config"); return { provider: "p", model: "test" } },
    history: () => history, tools() { calls.push("tools"); return [] },
    system() { calls.push("system"); return "small" },
  })
  try {
    await client.run("one")
    await client.run("two")
    const { signal } = new AbortController()
    for (const step of [1, 2]) {
      await compactor.beforeStep({ turn: 3, step, messages: history.messages(), snapshot: history.snapshot(),
        signal, emit: async () => undefined })
    }
    expect(calls).toMatchInlineSnapshot(`
      [
        "tools",
        "system",
        "config",
        "tools",
        "system",
        "config",
      ]
    `)
    expect([model.reads, model.returns]).toEqual([0, 0])
  } finally { await client.close() }
})
