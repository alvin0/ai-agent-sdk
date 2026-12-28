import { expect, it, vi } from "vitest"
import {
  createAgentRuntime, defineAgent, ModelRegistry, ToolCallId, type RuntimeAgentRunEvent, type RuntimeAgentSession,
  type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"
import { answer, round, say, Script, sleep, tool } from "./upgrade-fixture"
import { frames, letters, protocols, text, type Protocol } from "./upgrade-stream-pipeline-fixture"

const tokens = { inputTokens: 3, outputTokens: 2, totalTokens: 5 }
const encoder = new TextEncoder()

function fixture(protocol: Protocol) {
  const lines = frames(protocol)
  const events = lines.map(line => encoder.encode(line))
  const bytes = encoder.encode(lines.join(""))
  let parts = events
  const fetch = async () => {
    let offset = 0
    return new Response(new ReadableStream<Uint8Array>({
      pull(controller) {
        const piece = parts[offset++]
        if (piece) controller.enqueue(piece)
        else controller.close()
      },
    }), { headers: { "content-type": "text/event-stream" } })
  }
  const options = { apiKey: "fixture", fetch }
  const plugins = {
    responses: () => openAiPlugin(options),
    chat: () => openAiPlugin({ ...options, api: "chat-completions" }),
    anthropic: () => anthropicPlugin(options),
    gemini: () => geminiPlugin(options),
  }
  const provider = protocol === "responses" || protocol === "chat" ? "openai" : protocol
  return { events, bytes, use(pieces: typeof events) { parts = pieces }, plugin: plugins[protocol](), provider }
}

async function setup(protocol: Protocol) {
  const input = fixture(protocol)
  const runtime = await createAgentRuntime({ providers: [input.plugin] })
  const agent = runtime.agent({ id: "a", instructions: "Test", model: { provider: input.provider, id: "gpt-6-luna" } })
  return { ...input, runtime, session: () => agent.createSession({}) }
}

// Compare complete receipts, excluding clock samples and generated correlation values.
function stable(value: unknown) {
  const timing = /^(at|startedAt|endedAt|durationMs|firstOutputMs|timestamp|createdAt|elapsedMs)$/
  return JSON.stringify(value, (key, item: unknown) => {
    if (timing.test(key)) return undefined
    if (typeof item !== "string") return item
    return item.replace(/[0-9a-f]{8}-[0-9a-f-]{27}|[0-9a-f]{16,32}/gu, "id")
  })
}

async function collect(session: RuntimeAgentSession) {
  const handle = session.stream("hi")
  const events: RuntimeAgentRunEvent[] = []
  for await (const event of handle) events.push(event)
  const result = await handle.result
  const history = session.snapshot().history
  await session.close()
  return { result, events, history }
}

it.each(protocols)("preserves every byte cut of %s through a local response", async protocol => {
  const f = await setup(protocol)
  try {
    const read = (parts: typeof f.events) => {
      f.use(parts)
      return collect(f.session())
    }
    const first = await read([f.bytes])
    const { result, events, history } = first
    expect(events.flatMap(e => e.type === "assistant-delta" ? [e.text] : [])).toEqual(letters)
    expect(events.map(e => e.sequence)).toEqual(events.map((_, index) => index + 1))
    expect(events.at(-1)).toMatchObject({ type: "usage", report: result.report })
    expect(result).toMatchObject({ text, completed: true, usage: { reported: tokens } })
    expect(result.report).toMatchObject({ status: "success", usage: { reported: tokens },
      modelCalls: [{ status: "success", reported: tokens, attempts: [{ status: "success" }] }], errors: [] })
    expect(history.entries.map(entry => entry.event.kind)).toEqual(["user", "assistant"])
    const expected = stable(first)
    expect(stable(await read(f.events))).toBe(expected)
    expect(stable(await read(Array.from(f.bytes, byte => Uint8Array.of(byte))))).toBe(expected)
    for (let i = 1; i < f.bytes.byteLength; i++) {
      const parts = [f.bytes.subarray(0, i), f.bytes.subarray(i)]
      expect(stable(await read(parts)), `split after byte ${i}`).toBe(expected)
    }
  } finally {
    await f.runtime.close()
  }
}, 240_000)

it("captures the listener at entry and preserves observer failures", async () => {
  const f = await setup("responses")
  try {
    const seen: string[] = []
    const options: { onEvent?: (event: RuntimeAgentRunEvent) => void } = {}
    const running = f.session().run("hi", options)
    options.onEvent = event => { seen.push(event.type) }
    expect((await running).text).toBe(text)
    expect(seen).toEqual([])
    const failed = f.session().run("hi", { onEvent(event) {
      if (event.type === "assistant-delta") throw new Error("observer")
    } })
    await expect(failed).rejects.toMatchObject({ code: "RUN_EVENT_OBSERVER_FAILED" })
  } finally {
    await f.runtime.close()
  }
})

it("aborts at a delta and closes a stopped reader", async () => {
  const f = await setup("responses")
  try {
    const controller = new AbortController()
    const running = f.session().run("hi", { signal: controller.signal, onEvent(event) {
      if (event.type === "assistant-delta") controller.abort(new Error("stop"))
    } })
    await expect(running).rejects.toBeDefined()
    const handle = f.session().stream("hi")
    const seen: string[] = []
    for await (const event of handle) {
      seen.push(event.type)
      if (event.type === "assistant-delta") break
    }
    expect(seen).toEqual(["turn-start", "step-start", "assistant-delta"])
    await expect(handle.result).rejects.toBeDefined()
  } finally {
    await f.runtime.close()
  }
})

it.each(["idle", "total"])("uses the %s deadline and cancels an open response", async mode => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  vi.spyOn(AbortSignal, "timeout").mockImplementation(ms => {
    const controller = new AbortController()
    setTimeout(() => controller.abort(new DOMException("timeout", "TimeoutError")), ms)
    return controller.signal
  })
  const started = Date.now()
  const cancelled: number[] = []
  let source!: ReadableStreamDefaultController<Uint8Array>
  const fetch = async () => new Response(new ReadableStream<Uint8Array>({
    start(controller) { source = controller },
    cancel() { cancelled.push(Date.now() - started) },
  }), { headers: { "content-type": "text/event-stream" } })
  const lines = frames("responses")
  const plugin = openAiPlugin({ apiKey: "fixture", fetch, streamIdleTimeoutMs: 50,
    ...mode === "total" ? { requestTimeoutMs: 65 } : {} })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const session = runtime.agent({ id: "a", instructions: "Test", model: { provider: "openai", id: "gpt-6-luna" } })
      .createSession({})
    const deltas: string[] = []
    const pending = session.run("hi", { onEvent(event) {
      if (event.type === "assistant-delta") deltas.push(event.text)
    } }).then(() => "success", () => "failed")
    await vi.advanceTimersByTimeAsync(0)
    for (const frame of lines.slice(0, 4)) {
      source.enqueue(encoder.encode(frame))
      await vi.advanceTimersByTimeAsync(10)
    }
    expect(deltas).toEqual(letters)
    const deadline = mode === "idle" ? 80 : 65
    await vi.advanceTimersByTimeAsync(deadline - 41)
    expect(cancelled).toEqual([])
    // The original async generator closes after its pending read completes.
    setTimeout(() => {
      if (!cancelled.length) source.enqueue(encoder.encode(lines[1]))
    }, 1)
    await vi.advanceTimersByTimeAsync(1)
    expect(deltas).toEqual(letters)
    expect([...cancelled]).toEqual([deadline])
    expect(await pending).toBe("failed")
  } finally {
    vi.restoreAllMocks()
    vi.useRealTimers()
    await runtime.close()
  }
})

it("cancels an outstanding read before a late body reply can reach the observer", async () => {
  let ready!: () => void
  const waiting = new Promise<void>(resolve => { ready = resolve })
  let settle!: (result: Awaited<ReturnType<ReadableStreamDefaultReader<Uint8Array>["read"]>>) => void
  const late = new Promise<Parameters<typeof settle>[0]>(resolve => { settle = resolve })
  const order: string[] = []
  const lines = frames("responses").map(frame => encoder.encode(frame))
  const fetch = async (_input: unknown, init?: RequestInit) => {
    init?.signal?.addEventListener("abort", () => order.push("signal"))
    let index = 0
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (index < 3) controller.enqueue(lines[index++]!)
        else ready()
      },
      cancel() { order.push("cancel") },
    }, { highWaterMark: 0 })
    const response = new Response(body, { headers: { "content-type": "text/event-stream" } })
    const get = body.getReader.bind(body)
    Object.defineProperty(body, "getReader", { value() {
      const reader = get()
      const read = reader.read.bind(reader)
      reader.read = () => index === 3 ? (ready(), late) : read()
      return reader
    } })
    return response
  }
  const runtime = await createAgentRuntime({ providers: [openAiPlugin({ apiKey: "fixture", fetch })] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Test", model: { provider: "openai", id: "gpt-6-luna" } })
    const controller = new AbortController()
    const run = agent.createSession({}).run("hi", { signal: controller.signal, onEvent(event) {
      if (event.type === "assistant-delta") order.push(event.text)
    } }).catch(() => order.push("rejected"))
    await waiting
    await new Promise(resolve => setTimeout(resolve, 0))
    controller.abort()
    order.push("stopped")
    await Promise.resolve()
    order.push("microtask")
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(order).toEqual(["A", "é", "signal", "stopped", "microtask", "cancel", "rejected"])
    settle({ done: false, value: lines[3]! })
    await run
    expect(order).toEqual(["A", "é", "signal", "stopped", "microtask", "cancel", "rejected"])
  } finally {
    settle({ done: true, value: undefined })
    await runtime.close()
  }
})

function scripted(script: Script) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], script)
  return defineAgent({ id: "a", instructions: "Test", provider: "p", model: "gpt-6-luna", tools: [tool()] })
    .createSession({ registry })
}

type Session = ReturnType<typeof scripted>
type Event = Awaited<ReturnType<Session["stream"]>> extends AsyncIterable<infer E> ? E : never

const pieces = ["é", "a\n", "🌱", '"b"', "e\u0301", "\u0000", "z"]
function openText(): StreamChunk[] {
  return [{ type: "block-start", index: 0, blockType: "text" },
    ...pieces.map(text => ({ type: "text-delta" as const, index: 0, text })),
    ...round([say(pieces.join(""))])]
}

function checkDeltas(events: Event[]) {
  const deltas = events.filter(event => event.type === "text-delta")
  const trace = deltas[0]!.trace
  expect(Object.keys(trace).sort()).toEqual(["parentSpanId", "spanId", "traceId"])
  expect(deltas).toStrictEqual(pieces.map(text => ({ type: "text-delta", index: 0, text, phase: "unknown", trace })))
  expect(new Set(deltas).size).toBe(pieces.length)
  expect(new Set(deltas.map(event => event.trace)).size).toBe(pieces.length)
  expect(deltas.every(event => Object.isFrozen(event) && Object.isFrozen(event.trace))).toBe(true)
}

it("leaves all retained listener events and their individual frozen traces intact", async () => {
  const session = scripted(new Script([openText()]))
  const saved: Event[] = [], copies: Event[] = []
  try {
    await session.run("hi", { onEvent(event) { saved.push(event); copies.push(structuredClone(event)) } })
    expect(saved).toStrictEqual(copies)
    checkDeltas(saved)
  } finally { await session.close() }
})

it("keeps an in-progress block independent of a listener installed after its first delta", async () => {
  const script = new Script([openText()], true)
  const session = scripted(script)
  const options: { onEvent?: (event: Event) => void } = {}
  const seen: Event[] = []
  script.beforeChunk = chunk => {
    if (chunk.type === "text-delta" && chunk.text === pieces[1]) options.onEvent = event => { seen.push(event) }
  }
  try {
    expect((await session.run("hi", options)).text).toBe(pieces.join(""))
    expect(options.onEvent).toBeDefined()
    expect(seen).toEqual([])
  } finally { await session.close() }
})

it("keeps all the deltas of a slow reader even when the model finishes first", async () => {
  const session = scripted(new Script([openText()]))
  const stream = session.stream("hi")
  const saved: Event[] = []
  try {
    for await (const event of stream) {
      saved.push(event)
      if (event.type === "text-delta") await sleep(3)
    }
    expect((await stream.result).text).toBe(pieces.join(""))
    checkDeltas(saved)
  } finally { await session.close() }
})

it("preserves the indices and phases of two concurrently open blocks", async () => {
  const chunks: StreamChunk[] = [
    { type: "block-start", index: 0, blockType: "text" },
    { type: "block-start", index: 1, blockType: "text" },
  ]
  for (const text of letters) {
    chunks.push({ type: "text-delta", index: 0, text, phase: "commentary" })
    chunks.push({ type: "text-delta", index: 1, text: text + "!", phase: "final-answer" })
  }
  const session = scripted(new Script([[...chunks, ...round([say(text, "commentary"),
    say(letters.map(c => c + "!").join(""), "final-answer")])]]))
  const seen: unknown[] = []
  try {
    await session.run("hi", { onEvent(event) {
      if (event.type === "text-delta") seen.push([event.index, event.text, event.phase])
    } })
    expect(seen).toEqual(letters.flatMap(c => [[0, c, "commentary"], [1, c + "!", "final-answer"]]))
  } finally { await session.close() }
})

it("delivers reasoning and assembles tool arguments without leaking argument deltas", async () => {
  const script = new Script([[
    { type: "block-start", index: 0, blockType: "reasoning" },
    { type: "reasoning-delta", index: 0, text: "one", kind: "summary" },
    { type: "reasoning-delta", index: 0, text: "two", kind: "summary" },
    { type: "block-end", index: 0, block: { type: "reasoning", text: "onetwo", kind: "summary" } },
    { type: "tool-call-delta", index: 1, id: ToolCallId("c"), name: "t", argumentsDelta: '{"q":' },
    { type: "tool-call-delta", index: 1, id: ToolCallId("c"), argumentsDelta: '123}' },
    { type: "finish", reason: { kind: "tool-calls" } },
  ], answer()])
  const session = scripted(script)
  const seen: Event[] = []
  try {
    await session.run("hi", { onEvent(event) { seen.push(event) } })
    expect(seen.flatMap(e => e.type === "reasoning-delta" ? [[e.index, e.text, e.reasoningKind]] : []))
      .toEqual([[0, "one", "summary"], [0, "two", "summary"]])
    expect(seen.map(event => event.type)).not.toContain("tool-call-delta")
    expect(script.requests[1]?.messages.flatMap(message => message.content))
      .toContainEqual(expect.objectContaining({ type: "tool-call", name: "t", id: "c", arguments: '{"q":123}' }))
  } finally { await session.close() }
})

it("discards a body publication when abort closes the cursor between promise reactions", async () => {
  const stop = new AbortController()
  const lines = frames("responses").map(frame => encoder.encode(frame))
  const seen: string[] = []
  const fetch = async () => {
    let index = 0
    const body = new ReadableStream<Uint8Array>({
      async pull(controller) {
        await sleep(0)
        if (index === lines.length) return controller.close()
        controller.enqueue(lines[index++]!)
        if (index === 4) {
          await undefined
          await undefined
          stop.abort()
        }
      },
    }, { highWaterMark: 0 })
    return new Response(body, { headers: { "content-type": "text/event-stream" } })
  }
  const runtime = await createAgentRuntime({ providers: [openAiPlugin({ apiKey: "fixture", fetch })] })
  try {
    const agent = runtime.agent({ id: "a", instructions: "Test", model: { provider: "openai", id: "gpt-6-luna" } })
    const session = agent.createSession({})
    const pending = session.run("hi", { signal: stop.signal, onEvent(event) {
      if (event.type === "assistant-delta") seen.push(event.text)
    } })
    await expect(pending).rejects.toThrow()
    await session.close()
    expect(seen).toEqual(["A", "é"])
  } finally { await runtime.close() }
})
