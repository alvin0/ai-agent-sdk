import { expect, it } from "vitest"
import {
  createCoreSpan, ModelAdapter, ModelRegistry, ToolCallId, type ObservationEvent, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it("publishes hook observations and held tool results in callback order", async () => {
  const sequence: string[] = []
  const events: ObservationEvent[] = []
  let calls = 0
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      sequence.push("adapter")
      if (++calls === 1) {
        yield {
          type: "block-end", index: 0,
          block: { type: "tool-call", id: ToolCallId("inspect"), name: "read", arguments: "{}" },
        }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
      }
      yield { type: "usage", usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } }
      yield { type: "finish", reason: { kind: calls === 1 ? "tool-calls" : "stop" } }
    }
  }())
  const session = defineAgent({
    id: "observed-hooks", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Review the fixture.", compaction: false,
    tools: [defineTool({
      name: "read", description: "Read fixture.", parameters: { type: "object" },
      execute() { sequence.push("tool body"); return "Read." },
    })],
  }).createSession({
    registry,
    hooks: {
      beforeStep() { sequence.push("beforeStep"); return { kind: "proceed" } },
      checkpoint() { sequence.push("checkpoint") },
      afterToolBatch() { sequence.push("afterToolBatch") },
      beforeCompletion() { sequence.push("beforeCompletion") },
      onTurnEnd() { sequence.push("onTurnEnd") },
    },
    observation: {
      mode: "operational",
      openSpan: createCoreSpan,
      capture(event) {
        events.push(event)
        if (event.name === "sdk.hook.call") {
          sequence.push(event.phase === "start" ? `hook start ${String(event.data?.name)}` : "hook end")
        } else if (event.name === "sdk.tool.call") {
          sequence.push(`tool ${event.phase}`)
        } else if (event.name === "sdk.memory.operation" && event.data?.action === "render") {
          sequence.push("memory render")
        }
        return { eventId: event.eventId, status: "accepted", durable: false, boundary: "none" }
      },
    },
  })
  try {
    const result = await session.run("Check.")
    expect(result.text).toBe("Checked.")
    // The end of the tool is told while the callback runs. Their first moments have no fixed order.
    expect(sequence.splice(sequence.indexOf("hook start afterToolBatch") + 1, 2).sort()).toEqual([
      "afterToolBatch", "tool end",
    ])
    expect(sequence).toEqual([
      "hook start beforeStep", "memory render", "beforeStep", "hook end",
      "hook start checkpoint", "checkpoint", "hook end", "adapter",
      "tool start", "checkpoint", "hook start checkpoint", "hook end", "tool body",
      "hook start afterToolBatch", "hook end",
      "hook start beforeStep", "memory render", "beforeStep", "hook end",
      "hook start checkpoint", "checkpoint", "hook end", "adapter",
      "hook start beforeCompletion", "beforeCompletion", "hook end",
      "hook start onTurnEnd", "onTurnEnd", "hook end",
    ])
    expect(events.map(event => event.sequence)).toEqual(events.map((_, index) => index + 1))
    expect(events.at(-1)).toMatchObject({ name: "sdk.agent.run", phase: "end" })
  } finally {
    await session.close()
  }
})
