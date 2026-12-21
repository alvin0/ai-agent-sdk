import { expect, it } from "vitest"
import { createCoreSpan, defineContextSection, ModelAdapter, ModelRegistry, type GenerateOptions, type ObservationEvent, type ObservationPort, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, type AgentSession } from "@alvin0/ai-agent-sdk-core/agent"

it.each([false, true])("commits a section before resolving its following sibling, with observation=%s", async observed => {
  const registry = new ModelRegistry()
  const requests: GenerateOptions[] = []
  const captured: ObservationEvent[] = []
  const observation: ObservationPort = {
    mode: "operational",
    openSpan: createCoreSpan,
    capture(event) {
      captured.push(event)
      return { eventId: event.eventId, status: "accepted", durable: false, boundary: "none" }
    },
  }
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(input)
      yield { type: "text-delta", index: 0, text: "Updated." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const definition = defineAgent({
    id: "owned-context", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Use the latest context.", compaction: false,
  })
  let revision = "first"
  const session: AgentSession = definition.createSession({
    registry,
    ...(observed ? { observation } : {}),
    contextSections: [
      defineContextSection({ id: "facts", resolve: () => ({ revision, text: revision }) }),
      defineContextSection({ id: "dependent-facts", resolve: () => {
        const source = session.history.messages().find(message =>
          message.source.kind === "app" && message.source.producer === "context-section:facts")
        const block = source?.content[0]
        return { revision, text: block?.type === "text" ? "Saw " + block.text : "Missing" }
      } }),
    ],
  })
  try {
    await session.run("Check the first revision.")
    revision = "second"
    await session.run("Check the second revision.")
    expect(requests.map(request => request.messages.flatMap(message =>
      message.source.kind === "app" && message.source.producer?.startsWith("context-section:")
        ? message.content : []))).toEqual([
      [{ type: "text", text: "first" }, { type: "text", text: "Saw first" }],
      [{ type: "text", text: "second" }, { type: "text", text: "Saw second" }],
    ])
    if (observed) expect(captured.length).toBeGreaterThan(0)
  } finally {
    await session.close()
  }
})
