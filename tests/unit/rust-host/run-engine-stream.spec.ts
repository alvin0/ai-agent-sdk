import { streamFailure } from "./run-engine-reference.ts"
import { afterEach, expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

function deferred() {
  let resolve!: () => void
  const promise = new Promise<void>(done => { resolve = done })
  return { promise, resolve }
}

const runtime = requireRustRuntime()
const binding = runtime as typeof runtime & {
  RunEventsHandle: new (maxEvents: number, maxBytes: number) => object
}
const Events = binding.RunEventsHandle

afterEach(() => {
  binding.RunEventsHandle = Events
})

it("buffers public events in Rust while the result and report settle independently", async () => {
  let queues = 0
  binding.RunEventsHandle = new Proxy(Events, {
    construct(target, args, receiver) {
      queues++
      return Reflect.construct(target, args, receiver)
    },
  })
  const registry = new ModelRegistry()
  let correlation: NonNullable<Parameters<ModelAdapter["stream"]>[1]>["correlation"]
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(
      _options: Parameters<ModelAdapter["stream"]>[0],
      context?: Parameters<ModelAdapter["stream"]>[1],
    ): AsyncGenerator<StreamChunk> {
      correlation = context?.correlation
      yield { type: "text-delta", index: 0, text: "Verified" }
      yield { type: "text-delta", index: 0, text: " the report." }
      yield { type: "usage", usage: { inputTokens: 8, outputTokens: 3, totalTokens: 11 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "stream-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry })
  try {
    const stream = session.stream("Test the stream.")
    expect(queues).toBe(0)
    const response = await stream.result
    expect(response.text).toBe("Verified the report.")
    expect(await stream.report).toBe(response.report)
    const events = []
    for await (const event of stream) events.push(event)
    expect(events.map(event => event.type)).toEqual(
      expect.arrayContaining(["agent-start", "turn-start", "text-delta", "text-end", "turn-end", "agent-end"]),
    )
    expect(events.filter(event => event.type === "text-delta").map(event => event.text)).toEqual([
      "Verified", " the report.",
    ])
    expect(events.at(-1)?.type).toBe("agent-end")
    const chat = events.find(event => event.type === "span-start" && event.kind === "chat")
    const assistant = events.find(event => event.type === "assistant-message")
    expect(chat).toMatchObject({ trace: { traceId: response.outcome.traceId } })
    expect(assistant).toMatchObject({ trace: chat && "trace" in chat ? chat.trace : undefined })
    expect("traceId" in stream ? stream.traceId : undefined).toBe(response.report.traceId)
    expect(response.report.traceId).not.toBe(response.outcome.traceId)
    expect(response.report.operationCounts.hook).toMatchObject({ total: 1, success: 1 })
    expect(response.report.operationCounts.memory).toMatchObject({ total: 2, success: 2 })
    expect(correlation).toMatchObject({
      traceId: response.report.traceId, parentSpanId: expect.any(String),
      runId: response.report.runId, modelCallId: response.report.modelCalls[0]?.modelCallId,
      conversationId: session.conversationId, sessionId: session.conversationId,
    })
    await expect(stream[Symbol.asyncIterator]().next()).rejects.toThrow("can only be iterated once")
  } finally {
    await session.close()
  }
})

it("delivers available public text before the provider finishes", async () => {
  const waiting = deferred()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "First chunk." }
      await waiting.promise
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "live-stream-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry })
  const handle = session.stream("Produce one chunk.")
  const events = handle[Symbol.asyncIterator]()
  try {
    let next = await events.next()
    while (!next.done && next.value.type !== "text-delta") next = await events.next()
    expect(next).toMatchObject({ done: false, value: { text: "First chunk." } })
    waiting.resolve()
    expect((await handle.result).text).toBe("First chunk.")
  } finally {
    waiting.resolve()
    await events.return?.()
    await session.close()
  }
})

it("retains the run report when the event count limit rejects an entire batch", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "bounded-stream-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry, eventBufferLimits: { maxEvents: 1 } })
  try {
    const handle = session.stream("Test the event budget.")
    const report = await handle.report
    expect(report).toMatchObject({ status: "error" })
    await expect(handle.result).rejects.toMatchObject({ code: "LEDGER_LIMIT_EXCEEDED", report })
  } finally {
    await session.close()
  }
})

it("retries provider errors without publishing the failed request to history", async () => {
  async function attempt() {
    const registry = new ModelRegistry()
    const receipts: unknown[] = []
    let calls = 0
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(): AsyncGenerator<StreamChunk> {
        calls++
        if (calls === 1) {
          yield { type: "text-delta", index: 0, text: "Discarded" }
          yield { type: "finish", reason: { kind: "error", failure: { message: "Try again", code: "SERVER" } } }
          return
        }
        yield { type: "text-delta", index: 0, text: "Retried" }
        yield { type: "usage", usage: { inputTokens: 2, outputTokens: 1, totalTokens: 3 } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const session = defineAgent({
      id: "retry-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
      instructions: "Report your findings.", compaction: false,
    }).createSession({ registry, hooks: {
      onRequestError({ step, consecutiveFailures, retries, failure, snapshot }) {
        receipts.push({ step, consecutiveFailures, retries, failure, history: snapshot.entries.map(({ event }) => event.kind) })
        return "retry"
      },
    } })
    try {
      const { outcome } = await session.run("Read the report.")
      return {
        text: outcome.text, reason: outcome.reason, steps: outcome.steps, calls, receipts,
        history: session.history.messages().map(({ role, content }) => ({ role, content })),
      }
    } finally {
      await session.close()
    }
  }
  expect(await attempt()).toEqual(streamFailure)
})

it("settles on cancellation while a provider read is parked and retains the received text", async () => {
  const controller = new AbortController()
  const waiting = deferred()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 4, text: "Partial answer." }
      await waiting.promise
    }
  }())
  const session = defineAgent({
    id: "cancel-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry, runtimeLimits: { teardownTimeoutMs: 20 } })
  const handle = session.stream("Produce a partial response.", { signal: controller.signal })
  try {
    await expect((async () => {
      for await (const event of handle) {
        if (event.type === "text-delta") controller.abort()
      }
    })()).rejects.toThrow(/aborted/i)
    const report = await handle.report
    await expect(handle.result).rejects.toMatchObject({ report: { status: "aborted" } })
    expect(report.status).toBe("aborted")
    expect(session.lastOutcome()?.text).toBe("Partial answer.")
    expect(session.history.snapshot().entries.map(entry => entry.event)).toEqual([
      expect.objectContaining({ kind: "user" }),
      expect.objectContaining({ kind: "assistant", interrupted: true }),
      expect.objectContaining({ kind: "user", message: expect.objectContaining({ source: { kind: "app", producer: "turn-interrupted" } }) }),
    ])
    expect(session.isRunning).toBe(false)
  } finally {
    waiting.resolve()
    await session.close()
  }
})


it("waits for an admitted tool to settle after cancellation", async () => {
  const controller = new AbortController()
  const running = deferred()
  const stopped = deferred()
  const cleanup = deferred()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield {
        type: "block-end", index: 0,
        block: { type: "tool-call", id: ToolCallId("cleanup-tool"), name: "lookup", arguments: "{}" },
      }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const tool = defineTool({
    name: "lookup", description: "Read the local report.", parameters: { type: "object" },
    async execute(_, { signal }) {
      signal.addEventListener("abort", () => stopped.resolve(), { once: true })
      running.resolve()
      await cleanup.promise
      return "closed"
    },
  })
  const session = defineAgent({
    id: "tool-cancel-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", tools: [tool], compaction: false,
  }).createSession({ registry })
  const result = session.run("Read the report.", { signal: controller.signal })
  try {
    await running.promise
    const rejectedInvocation = { onEvent() {} }
    await expect(session.run("Do not overlap.", rejectedInvocation)).rejects.toThrow("agent session 'tool-cancel-test' is already running")
    expect(() => session.stream("Do not overlap.", rejectedInvocation)).toThrow("agent session 'tool-cancel-test' is already running")
    const cancelled = expect(result).rejects.toMatchObject({ report: { status: "aborted" } })
    controller.abort()
    await stopped.promise
    await new Promise<void>(resolve => setImmediate(resolve))
    expect(session.isRunning).toBe(true)
    cleanup.resolve()
    await cancelled
    expect(session.isRunning).toBe(false)
  } finally {
    cleanup.resolve()
    await session.close()
  }
})

it("publishes the owned checkpoint and resets the transcript and pinned memory together", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Complete." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "checkpoint-test", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry })
  try {
    const memory = session.memory
    const initial = memory.remember({ id: "initial", kind: "fact", content: "Initial memory" })
    await session.run("First request.")
    expect(session.memory).toBe(memory)
    expect(memory.items()[0]).toBe(initial)
    const added = memory.remember({ id: "after", kind: "fact", content: "Memory after the first turn" })
    expect(memory.items().at(-1)).toBe(added)
    expect(memory.snapshot().items.at(-1)).not.toBe(added)
    const saved = session.snapshot()
    expect(saved.history.entries.map(({ event }) => event.kind)).toEqual(["user", "assistant"])
    expect(saved.memory.items.map(({ id }) => id)).toEqual(["initial", "original-objective", "after"])
    expect(Object.isFrozen(saved.history.entries)).toBe(true)
    expect(session.hasUnansweredInput()).toBe(false)
    session.reset()
    expect(session.conversationId).not.toBe(saved.conversationId)
    expect(session.snapshot().history.entries).toEqual([])
    expect(session.memory.items()).toEqual([])
    expect(memory.items()).toEqual(saved.memory.items)
  } finally {
    await session.close()
  }
})

it("lets an eager result settle when its iterator returns before the first read", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "The run still settles." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "early-return", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry })
  try {
    const handle = session.stream("Read the report.")
    const iterator = handle[Symbol.asyncIterator]()
    await expect(iterator.return?.()).resolves.toMatchObject({ done: true })
    await expect(handle.result).resolves.toMatchObject({ text: "The run still settles." })
    await expect(handle.report).resolves.toMatchObject({ status: "success" })
  } finally {
    await session.close()
  }
})

it("delivers the opening batch in the start publication to a waiting reader", async () => {
  const runtime = binding as typeof binding & {
    AgentSessionEngine: { prototype: { startAttached(input: string, maxEvents: number, maxBytes: number): string } }
    RunEventsHandle: { prototype: { take(): string } }
  }
  const start = vi.spyOn(runtime.AgentSessionEngine.prototype, "startAttached")
  const read = vi.spyOn(runtime.RunEventsHandle.prototype, "take")
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Complete." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "publication-batch", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Report your findings.", compaction: false,
  }).createSession({ registry })
  const handle = session.stream("Verify.")
  const iterator = handle[Symbol.asyncIterator]()
  try {
    expect((await iterator.next()).value).toMatchObject({ type: "agent-start" })
    expect(read).not.toHaveBeenCalled()
    const opening = start.mock.results[0]
    expect(opening?.type).toBe("return")
    expect(JSON.parse(opening?.value as string).events[0]).toMatchObject({ type: "agent-start" })
    for (;;) {
      const event = await iterator.next()
      if (event.done) break
    }
    expect((await handle.result).text).toBe("Complete.")
    expect(read).not.toHaveBeenCalled()
  } finally {
    start.mockRestore()
    read.mockRestore()
    await session.close()
  }
})

const sharedAnswer = 'abc\n"\\\u0000\ud800\ue000☀'.repeat(8192)

function answerSession(maxEvents: number, maxBytes: number) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "partial" }
      yield { type: "block-end", index: 0, block: { type: "text", text: sharedAnswer } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  return defineAgent({
    id: "terminal-delivery", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Answer.", compaction: false,
  }).createSession({ registry, eventBufferLimits: { maxEvents, maxBytes } })
}

it("admits one event at a time and keeps the authoritative answer lossless", async () => {
  const session = answerSession(1, 300_000)
  try {
    const handle = session.stream("Check.")
    const order = []
    for await (const event of handle) {
      order.push(event.type)
      if (event.type === "text-end" || event.type === "assistant-text") expect(event.text).toBe(sharedAnswer)
      if (event.type === "assistant-message") expect(event.message.content[0]).toMatchObject({ text: sharedAnswer })
      if (event.type === "turn-end" || event.type === "agent-end") expect(event.outcome.text).toBe(sharedAnswer)
    }
    expect(order).toEqual(["agent-start", "span-start", "turn-start", "span-start", "step-start",
      "text-delta", "text-end", "span-end", "step-end", "assistant-message", "assistant-text", "span-end",
      "turn-end", "agent-end"])
    const response = await handle.result
    expect(response.text).toBe(sharedAnswer)
    expect(response.message?.content[0]).toMatchObject({ text: sharedAnswer })
    expect(response.outcome.text).toBe(sharedAnswer)
    expect(session.snapshot().history.entries.at(-1)?.event).toMatchObject({ kind: "assistant", message: response.message })
  } finally {
    await session.close()
  }
})

it("charges the expanded UTF-8 width and drains the accepted prefix before the same overflow error", async () => {
  const session = answerSession(100, 300_000)
  try {
    const handle = session.stream("Check.")
    const error = await handle.result.then(() => undefined, reason => reason)
    const report = await handle.report
    expect(report.status).toBe("error")
    expect(error).toMatchObject({ code: "LEDGER_LIMIT_EXCEEDED", report })
    const order: string[] = []
    const drain = async () => { for await (const event of handle) order.push(event.type) }
    await expect(drain()).rejects.toBe(error)
    expect(order).toEqual(["agent-start", "span-start", "turn-start", "span-start", "step-start", "text-delta", "text-end"])
  } finally {
    await session.close()
  }
})
