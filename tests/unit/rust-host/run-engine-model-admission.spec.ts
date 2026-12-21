import { afterEach, expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const runtime = requireRustRuntime()
const carrier = runtime as typeof runtime & { AgentSessionEngine: new (config: string) => object }
const SessionEngine = carrier.AgentSessionEngine

afterEach(() => {
  carrier.AgentSessionEngine = SessionEngine
})

it.each([
  { maxEvents: 3, code: "MODEL_RESPONSE_TOO_LARGE" },
  { maxEvents: 40, code: "INVALID_MODEL_STREAM" },
])("charges suppressed deltas and stops after a terminal chunk under $maxEvents", async ({ maxEvents, code }) => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "block-end", index: 0, block: { type: "text", text: "Canonical." } }
      yield { type: "text-delta", index: 0, text: "Suppressed." }
      yield { type: "finish", reason: { kind: "stop" } }
      yield { type: "text-delta", index: 1, text: "After finish." }
    }
  }())
  const session = defineAgent({
    id: "stream-limits", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the facts.", compaction: false,
  }).createSession({ registry, runtimeLimits: { maxModelStreamEvents: maxEvents } })
  try {
    const run = session.stream("Inspect the response.")
    const deltas = []
    for await (const event of run) if (event.type === "text-delta") deltas.push(event.text)
    expect(deltas).toEqual([])
    expect((await run.result).outcome.reason).toMatchObject({ kind: "error", failure: { code } })
  } finally {
    await session.close()
  }
})

it("restores the committed Rust transcript and resumes the human-input turn number", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: Parameters<ModelAdapter["stream"]>[0]): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: `Messages: ${options.messages.length}` }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const definition = defineAgent({
    id: "restored-history", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the facts.", compaction: false,
  })
  const original = definition.createSession({ registry })
  let snapshot
  try {
    await original.run("First input.")
    snapshot = original.snapshot()
  } finally {
    await original.close()
  }
  const resumed = definition.resumeSession({ registry, snapshot })
  try {
    expect(resumed.conversationId).toBe(snapshot.conversationId)
    expect(resumed.snapshot()).toEqual(snapshot)
    const run = resumed.stream("Second input.")
    const turns = []
    for await (const event of run) {
      if (event.type === "turn-start") turns.push(event.turn)
    }
    expect(turns).toEqual([2])
    expect((await run.result).text).toBe("Messages: 4")
    expect(resumed.history.messages()).toHaveLength(4)
  } finally {
    await resumed.close()
  }
})

it("keeps closed session history, memory, and snapshots available", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "closed-transcript", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the facts.", compaction: false,
  }).createSession({ registry })
  const closed = vi.spyOn(SessionEngine.prototype as { closedCheckpoint(): string }, "closedCheckpoint")
  try {
    await session.run("Check the report.")
    const memory = session.memory
    const before = session.snapshot()
    await session.close()
    expect(closed).toHaveBeenCalledTimes(1)
    expect(session.isRunning).toBe(false)
    expect(session.history.snapshot()).toEqual(before.history)
    expect(session.memory).toBe(memory)
    expect(session.snapshot()).toEqual(before)
    await expect(session.run("Repeat.")).rejects.toThrow()
  } finally {
    try { await session.close() } finally { closed.mockRestore() }
  }
})

it("forwards explicit text and media policies while retaining the tool choice in the chat span", async () => {
  async function run() {
    let starts = 0
    carrier.AgentSessionEngine = new Proxy(SessionEngine, {
      construct(target, args, derived) {
        starts++
        return Reflect.construct(target, args, derived)
      },
    })
    const requests: unknown[] = []
    const registry = new ModelRegistry()
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(options: Parameters<ModelAdapter["stream"]>[0]): AsyncGenerator<StreamChunk> {
        requests.push({
          toolChoice: options.toolChoice, outputFormat: options.outputFormat,
          imagePolicy: options.imagePolicy, documentPolicy: options.documentPolicy, tools: options.tools,
        })
        yield { type: "text-delta", index: 0, text: "Finished." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const session = defineAgent({
      id: "explicit-model-options", provider: "offline", model: "gpt-6-luna", mode: "basic",
      instructions: "Answer the question.", toolChoice: "auto",
    }).createSession({ registry, compaction: false })
    try {
      const handle = session.stream("Read the record.", {
        outputFormat: { type: "text" }, imagePolicy: "project", documentPolicy: "strict",
      })
      const choices: unknown[] = []
      for await (const event of handle) {
        if (event.type === "span-start" && event.kind === "chat") choices.push((event.input as { toolChoice?: unknown } | undefined)?.toolChoice)
      }
      expect((await handle.result).text).toBe("Finished.")
      expect(starts).toBe(1)
      return { requests, choices }
    } finally {
      await session.close()
    }
  }

  const result = await run()
  expect(result).toEqual({
    requests: [{ toolChoice: "auto", outputFormat: { type: "text" }, imagePolicy: "project", documentPolicy: "strict", tools: undefined }],
    choices: ["auto"],
  })
})
