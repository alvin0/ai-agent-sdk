import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("admits sibling around callbacks before either settles and keeps tool result order", async () => {
  const registry = new ModelRegistry()
  let rounds = 0
  let release!: () => void
  const adjacent = new Promise<void>(resolve => { release = resolve })
  const opened: string[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (++rounds === 1) {
        for (const [index, id] of ["first", "second"].entries()) {
          yield { type: "block-end", index, block: {
            type: "tool-call", id: ToolCallId(id), name: "inspect", arguments: JSON.stringify({ index }),
          } }
        }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const inspect = defineTool({
    name: "inspect", description: "Inspect an offline row.",
    parameters: { type: "object" }, isConcurrencySafe: () => true, timeoutMs: 1000,
    parse: value => value as { index: number }, execute: async ({ index }) => {
      if (index === 0) await adjacent
      return index
    },
  })
  const session = defineAgent({
    id: "around-wave", provider: "offline", model: "gpt-6-luna", instructions: "Inspect.",
    tools: [inspect], compaction: false,
  }).createSession({
    registry,
    interceptors: [{
      name: "observe-siblings",
      async around(call, next) {
        opened.push(call.callId)
        try {
          return await next()
        } finally {
          if (call.callId === "second") release()
        }
      },
    }],
  })
  try {
    const handle = session.stream("Inspect both.")
    const results: [string, boolean][] = []
    for await (const event of handle) {
      if (event.type === "tool-result") results.push([event.call.callId, event.result.isError])
    }
    expect(await handle.result).toMatchObject({ text: "done" })
    expect(opened).toEqual(["first", "second"])
    expect(results).toEqual([["first", false], ["second", false]])
  } finally {
    release()
    await session.close()
  }
})

it("settles an admitted next() independently of the interceptor's result", async () => {
  const registry = new ModelRegistry()
  const order: string[] = []
  let rounds = 0
  let release!: () => void
  let continuation: Promise<unknown> | undefined
  const waiting = new Promise<void>(resolve => { release = resolve })
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      order.push("model")
      if (++rounds === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("once"), name: "inspect", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        release()
        yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const inspect = defineTool({
    name: "inspect", description: "Inspect an offline row.", parameters: { type: "object" },
    execute: async () => {
      order.push("body")
      await waiting
      return "body-result"
    },
  })
  const session = defineAgent({
    id: "around-detached", provider: "offline", model: "gpt-6-luna", instructions: "Inspect.",
    tools: [inspect], compaction: false,
  }).createSession({
    registry,
    interceptors: [{
      name: "replace-result",
      async around(_call, next) {
        order.push("around")
        const promise = next()
        void promise.catch(() => {})
        continuation = promise
        return { content: [{ type: "text", text: "replacement" }], isError: false, value: "replacement" }
      },
    }],
  })
  try {
    const handle = session.stream("Inspect one.")
    const values: unknown[] = []
    for await (const event of handle) {
      if (event.type === "tool-result" && !event.result.isError) values.push(event.result.value)
    }
    expect(await handle.result).toMatchObject({ text: "done" })
    expect(values).toEqual(["replacement"])
    expect(order).toEqual(["model", "around", "body", "model"])
    await expect(continuation).resolves.toMatchObject({ value: "body-result", isError: false })
  } finally {
    release()
    await session.close()
  }
})

it("keeps the next round's arguments when an around-tool wave reuses a slot", async () => {
  const registry = new ModelRegistry()
  let round = 0
  const executions: number[] = []
  const observed: string[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      const index = ++round
      if (index <= 2) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("inspect-" + index), name: "inspect",
          arguments: JSON.stringify({ index }),
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const inspect = defineTool({
    name: "inspect", description: "Inspect an offline row.", parameters: { type: "object" },
    parse: value => value as { index: number },
    execute: ({ index }) => {
      executions.push(index)
      return index
    },
  })
  const session = defineAgent({
    id: "around-slot-ownership", provider: "offline", model: "gpt-6-luna", instructions: "Inspect.",
    tools: [inspect], compaction: false,
  }).createSession({
    registry,
    interceptors: [{
      name: "await-body",
      async around(call, next) {
        observed.push(call.callId)
        return await next()
      },
    }],
  })
  try {
    await expect(session.run("Inspect two rows.")).resolves.toMatchObject({ text: "done" })
    expect(observed).toEqual(["inspect-1", "inspect-2"])
    expect(executions).toEqual([1, 2])
    expect(round).toBe(3)
  } finally {
    await session.close()
  }
})
