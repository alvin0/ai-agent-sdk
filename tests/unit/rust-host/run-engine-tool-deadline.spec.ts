import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each([
  { body: 30, total: undefined, message: "the tool exceeded its 30ms time limit" },
  { body: 15, total: 60, message: "the tool exceeded its 15ms time limit" },
  { body: 60, total: 15, message: "the tool exceeded its configured time limit" },
])("uses the first of the configured tool deadlines, body=$body total=$total", async ({ body, total, message }) => {
  const render = vi.fn(() => [{ type: "text" as const, text: "Late result." }])
  const tool = defineTool({
    name: "lookup", description: "Check a record.", parameters: { type: "object" },
    timeoutMs: body, render,
    async execute(_, { signal }) {
      if (!signal.aborted) {
        await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), { once: true }))
      }
      return "late"
    },
  })
  const registry = new ModelRegistry()
  let calls = 0
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (calls++ === 0) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("timed-lookup"), name: "lookup", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const session = defineAgent({
    id: "owned-tool-deadline", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the fixture.", tools: [tool], compaction: false,
  }).createSession({ registry, ...(total === undefined ? {} : { runtimeLimits: { maxToolDurationMs: total } }) })
  try {
    const result = await session.run("Check.")
    expect(result.text).toBe("Checked.")
    expect(render.mock.calls).toEqual([["late", {}]])
    const event = session.history.entries().find(row => row.event.kind === "tool-result")?.event
    expect(event).toMatchObject({
      kind: "tool-result", result: { isError: true,
        error: { code: "TOOL_TIMEOUT", message } },
    })
  } finally {
    await session.close()
  }
})

it.each([false, true])("retains distinct tool signals until turn completion (stream %s)", async stream => {
  const registry = new ModelRegistry()
  const signals: AbortSignal[] = []
  let during: boolean[] = []
  const tool = defineTool({
    name: "read", description: "Read a row", parameters: { type: "object" },
    execute(_, { signal }) { signals.push(signal); return "ok" },
  })
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      if (signals.length === 0) {
        for (const index of [0, 1]) yield { type: "block-end", index, block: {
          type: "tool-call", id: ToolCallId("read-" + index), name: "read", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
        return
      }
      during = signals.map(signal => signal.aborted)
      yield { type: "block-end", index: 0, block: { type: "text", text: "Done" } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "reader", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Read.",
    tools: [tool], compaction: false,
  }).createSession({ registry })
  try {
    if (stream) {
      const events = session.stream("Read")
      for await (const _ of events) { /* drain */ }
      await events.result
    } else await session.run("Read")
    expect(new Set(signals).size).toBe(2)
    expect(during).toEqual([false, false])
    expect(signals.map(signal => signal.reason?.message)).toEqual(Array(2).fill("turn event consumer stopped"))
  } finally { await session.close() }
})
