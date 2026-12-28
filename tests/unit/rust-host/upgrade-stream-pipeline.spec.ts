import { expect, it, vi } from "vitest"
import {
  createAgentRuntime, type RuntimeAgentRunEvent, type RuntimeAgentSession,
} from "@alvin0/ai-agent-sdk-core"
import { openAiPlugin } from "@alvin0/ai-agent-sdk-provider-openai"
import { anthropicPlugin } from "@alvin0/ai-agent-sdk-provider-anthropic"
import { geminiPlugin } from "@alvin0/ai-agent-sdk-provider-gemini"

const text = "Aé🦋"
const letters = [...text]
const tokens = { inputTokens: 3, outputTokens: 2, totalTokens: 5 }
const encoder = new TextEncoder()
const protocols = ["responses", "chat", "anthropic", "gemini"] as const
type Protocol = typeof protocols[number]

function responses() {
  const item = { type: "message", id: "i", role: "assistant", status: "completed",
    content: [{ type: "output_text", text, annotations: [] }] }
  return [
    { type: "response.output_item.added", output_index: 0, item: { type: "message", id: "i" } },
    ...letters.map(delta => ({ type: "response.output_text.delta", item_id: "i", output_index: 0,
      content_index: 0, delta })),
    { type: "response.output_item.done", output_index: 0, item },
    { type: "response.completed", response: { id: "r", status: "completed", output: [item],
      usage: { input_tokens: 3, output_tokens: 2, total_tokens: 5 } } },
  ]
}

function chat() {
  return [
    ...letters.map(content => ({ choices: [{ index: 0, delta: { content } }] })),
    { choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
    { choices: [], usage: { prompt_tokens: 3, completion_tokens: 2, total_tokens: 5 } },
    "[DONE]",
  ]
}

function anthropic() {
  return [
    { type: "message_start", message: { id: "i", role: "assistant", usage: { input_tokens: 3, output_tokens: 0 } } },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    ...letters.map(text => ({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text } })),
    { type: "content_block_stop", index: 0 },
    { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 2 } },
    { type: "message_stop" },
  ]
}

function gemini() {
  return [
    { event_type: "step.start", index: 0, step: { type: "model_output" } },
    ...letters.map(text => ({ event_type: "step.delta", index: 0, delta: { type: "text", text } })),
    { event_type: "step.stop", index: 0 },
    { event_type: "interaction.completed", interaction: { status: "completed",
      usage: { total_input_tokens: 3, total_output_tokens: 2, total_tokens: 5 } } },
  ]
}

function frames(protocol: Protocol) {
  const events = { responses, chat, anthropic, gemini }[protocol]()
  return events.map(value => {
    if (typeof value === "string") return "data: [DONE]\r\n\r\n"
    const type = "type" in value ? value.type : undefined
    const name = "event_type" in value ? value.event_type : type
    const header = name === undefined ? "" : `event: ${name}\r\n`
    return `${header}data: ${JSON.stringify(value)}\r\n\r\n`
  })
}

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
