import { expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { defineAgent, type AgentRunEvent, UNCHANGED_ANSWER_MARKER } from "@alvin0/ai-agent-sdk-core/agent"

function fixture(replies: readonly (string | { selfCheck: true })[]) {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      const result = replies[requests.length]
      requests.push(options)
      if (result === undefined) throw new Error("Deep engine dispatched an unexpected model request")
      if (typeof result === "string") {
        yield { type: "text-delta", index: 0, text: result }
        yield { type: "finish", reason: { kind: "stop" } }
      } else {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("verified"), name: "submit_result",
          arguments: JSON.stringify({ summary: "Checked.", evidence: ["Fixture result"] }),
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      }
    }
  }())
  const session = defineAgent({
    id: "owned-deep", mode: "deep", provider: "offline", model: "gpt-6-luna",
    instructions: "Verify the fixture.", compaction: false,
  }).createSession({ registry })
  return { session, requests }
}

it("accepts a self-check in Rust and restores the checked draft without streaming the marker", async () => {
  const { session, requests } = fixture(["Original draft.", { selfCheck: true }, UNCHANGED_ANSWER_MARKER])
  try {
    const stream = session.stream("Check.")
    const events: AgentRunEvent[] = []
    for await (const event of stream) events.push(event)
    expect(requests).toHaveLength(3)
    expect(requests[0]?.tools).toMatchObject([{ name: "submit_result" }])
    expect(requests[1]?.messages.at(-1)?.source).toMatchObject({ kind: "app", producer: "deep-mode-self-check" })
    expect(events.filter(event => event.type === "text-delta").map(event => event.text)).toEqual(["Original draft."])
    expect(events.find(event => event.type === "assistant-replacement")).toMatchObject({
      message: { content: [{ type: "text", text: "Original draft." }] },
    })
    const result = await stream.result
    expect(result.outcome).toMatchObject({
      mode: "deep", completed: true, toolCalls: 0, steps: 3,
      completion: { summary: "Checked.", evidence: ["Fixture result"] },
    })
    expect(result.text).toBe("Original draft.")
    expect(session.history.entries().at(-1)?.surfaceOp).toMatchObject({ op: "replace" })
  } finally {
    await session.close()
  }
})

it("stops after the existing unverified-draft limit", async () => {
  const { session, requests } = fixture(["A.", "B.", "C."])
  try {
    const result = await session.run("Check.")
    expect(requests).toHaveLength(3)
    expect(result.text).toBe("C.")
    expect(result.outcome).toMatchObject({ mode: "deep", completed: false, steps: 3, reason: { kind: "completed" } })
    expect(result.outcome.completion).toBeUndefined()
  } finally {
    await session.close()
  }
})

it("runs the public low-level agent against its caller-owned history", async () => {
  const { History, runAgent } = await import("@alvin0/ai-agent-sdk-core/agent")
  const { createTextMessage } = await import("@alvin0/ai-agent-sdk-core")
  const { session, requests } = fixture(["Checked."])
  const history = new History()
  const row = history.append({ kind: "user", message: createTextMessage("Check.") })
  try {
    const events: AgentRunEvent[] = []
    for await (const event of runAgent({
      mode: "basic", history, registry: session.options.registry, config: { provider: "offline", model: "gpt-6-luna" },
    })) {
      events.push(event)
    }
    expect(requests).toHaveLength(1)
    expect(history.entries()[0]).toBe(row)
    expect(history.entries().at(-1)?.event.kind).toBe("assistant")
    expect(events[0]).toMatchObject({ type: "agent-start", mode: "basic" })
    expect(events.at(-1)).toMatchObject({ type: "agent-end", outcome: { mode: "basic", text: "Checked." } })
  } finally {
    await session.close()
  }
})
