import { afterEach, expect, it } from "vitest"
import { MessageId, ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool, ToolError } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const runtime = requireRustRuntime()
const carrier = runtime as typeof runtime & { AgentSessionEngine: new (input: string) => object }
const Engine = carrier.AgentSessionEngine

afterEach(() => {
  carrier.AgentSessionEngine = Engine
})

function enableEngine() {
  let sessions = 0
  carrier.AgentSessionEngine = new Proxy(Engine, {
    construct(target, args, receiver) {
      sessions++
      return Reflect.construct(target, args, receiver)
    },
  })
  return () => expect(sessions).toBe(1)
}

it("waits for the model checkpoint, skips a failed tool checkpoint, and continues in order", async () => {
  const assertEngine = enableEngine()
  const registry = new ModelRegistry()
  const order: string[] = []
  let launches = 0
  let release!: () => void
  let reached!: () => void
  const durable = new Promise<void>(resolve => { release = resolve })
  const checkpointStarted = new Promise<void>(resolve => { reached = resolve })
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      order.push("model")
      launches++
      if (launches === 1) {
        const id = ToolCallId("call-one")
        yield { type: "block-end", index: 0, block: { type: "tool-call", id, name: "persist", arguments: "{}" } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        expect(options.messages.at(-1)?.content[0]).toMatchObject({ type: "tool-result", isError: true })
        yield { type: "text-delta", index: 0, text: "No changes saved." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const tool = defineTool({
    name: "persist", description: "Save changes.", parameters: { type: "object" },
    execute: () => { order.push("tool"); return "Saved." },
  })
  const session = defineAgent({
    id: "checkpoints", provider: "offline", model: "gpt-6-luna", mode: "basic", tools: [tool],
    instructions: "Report the result.", compaction: false,
  }).createSession({
    registry,
    hooks: {
      async checkpoint(context) {
        order.push(context.kind)
        if (context.kind === "before-tool-dispatch") {
          expect(context.call.callId).toBe("call-one")
          expect(context.snapshot.entries.map(entry => entry.event.kind)).toEqual(["user", "assistant", "tool-call"])
          throw new Error("storage unavailable")
        }
        if (launches === 0) {
          expect(context.request.messages.at(-1)?.content[0]).toMatchObject({ type: "text", text: "Save." })
          reached()
          await durable
        }
      },
    },
  })
  try {
    const result = session.run("Save.")
    await checkpointStarted
    expect(launches).toBe(0)
    release()
    expect((await result).text).toBe("No changes saved.")
    expect(order).toEqual(["before-model-request", "model", "before-tool-dispatch", "before-model-request", "model"])
    expect(session.history.entries().find(entry => entry.event.kind === "tool-result")?.event).toMatchObject({
      result: { error: { code: "CHECKPOINT_FAILED", message: "history checkpoint failed: storage unavailable" } },
    })
    assertEngine()
  } finally {
    release()
    await session.close()
  }
})

it("continues and yields through the Rust turn gate with the same committed snapshot", async () => {
  const assertEngine = enableEngine()
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  const inspected: string[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      yield { type: "text-delta", index: 0, text: requests.length === 1 ? "First answer." : "Second answer." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "turn-gate", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Verify the facts.", compaction: false,
  }).createSession({
    registry,
    hooks: {
      beforeCompletion(context) {
        expect(context.canContinue).toBe(true)
        inspected.push(context.outcome.text)
        expect(context.snapshot.entries.at(-1)?.event.kind).toBe("assistant")
        if (requests.length === 1) return {
          kind: "continue",
          messages: [{
            id: MessageId("app-continuation"),
            role: "user",
            source: { kind: "app", producer: "fixture" },
            content: [{ type: "text", text: "Check the second finding." }],
          }],
        }
        return undefined
      },
      onTurnEnd(context) {
        expect(context.outcome.text).toBe("Second answer.")
        return { kind: "yield" }
      },
    },
  })
  try {
    const response = await session.run("Check the findings.")
    expect(requests).toHaveLength(2)
    expect(requests[1]?.messages.at(-1)?.content[0]).toMatchObject({ type: "text", text: "Check the second finding." })
    expect(inspected).toEqual(["First answer.", "Second answer."])
    expect(response.outcome).toMatchObject({ yielded: true, completed: false })
    assertEngine()
  } finally {
    await session.close()
  }
})

it("settles a fatal parallel tool and cancels its pending peer", async () => {
  const assertEngine = enableEngine()
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("first-slot"), name: "first", arguments: "{}",
      } }
      yield { type: "block-end", index: 1, block: {
        type: "tool-call", id: ToolCallId("second-slot"), name: "second", arguments: "{}",
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const cause = ToolError.fatal("work failed", "TOOL_FAILED")
  let admitPeer!: () => void
  let peerCancelled = false
  const admitted = new Promise<void>(resolve => { admitPeer = resolve })
  const first = defineTool({
    name: "first", description: "Run the first check.", parameters: { type: "object" },
    isConcurrencySafe: () => true,
    async execute() { await admitted; throw cause },
  })
  const second = defineTool({
    name: "second", description: "Run the second check.", parameters: { type: "object" },
    isConcurrencySafe: () => true,
    execute: (_, { signal }) => new Promise<void>(resolve => {
      signal.addEventListener("abort", () => { peerCancelled = true; resolve() }, { once: true })
      admitPeer()
    }),
  })
  const session = defineAgent({
    id: "fatal-tool-group", provider: "offline", model: "gpt-6-luna", mode: "basic",
    tools: [first, second], instructions: "Check the facts.", compaction: false,
  }).createSession({ registry })
  try {
    await expect(session.run("Check both sources.")).rejects.toMatchObject({ cause, code: "TOOL_FAILED" })
    expect(peerCancelled).toBe(true)
    expect(session.isRunning).toBe(false)
    assertEngine()
  } finally {
    await session.close()
  }
})
