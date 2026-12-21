import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it.each(["pressure", "context-overflow"] as const)(
  "resumes the suspended request from the Rust transcript after %s",
  async trigger => {
    const requests: string[] = []
    let ordinary = 0
    const registry = new ModelRegistry()
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
        const last = options.messages.at(-1)
        const summary = last?.source.kind === "app" && last.source.producer === "agent-compaction"
        requests.push(summary ? "summary" : "model")
        if (!summary && ++ordinary === 2 && trigger === "context-overflow") {
          yield {
            type: "finish",
            reason: {
              kind: "error",
              failure: { code: "CONTEXT_WINDOW_EXCEEDED", message: "Fixture context is full" },
            },
          }
          return
        }
        if (!summary && ordinary > 1) {
          expect(options.messages.some(message =>
            message.source.kind === "app" && message.source.producer.startsWith("agent-compaction:"),
          )).toBe(true)
        }
        yield {
          type: "text-delta", index: 0,
          text: summary ? "A checked summary." : ordinary === 1 ? "An observed result. ".repeat(200) : "Confirmed.",
        }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const session = defineAgent({
      id: "owned-maintenance", provider: "offline", model: "gpt-6-luna", mode: "basic",
      instructions: "Check the audit.",
      compaction: {
        auto: trigger === "pressure", compactionRetries: 0, maxOverflowRetries: 1,
        maxInputTokens: 350, retainTokens: 64,
      },
    }).createSession({ registry })
    try {
      await session.run("Record the initial result and its supporting evidence. ".repeat(100))
      const response = await session.run("Confirm the relevant evidence.")
      expect(response.text).toBe("Confirmed.")
      expect(requests).toEqual(trigger === "pressure"
        ? ["model", "summary", "model"]
        : ["model", "model", "summary", "model"])
      expect(session.history.entries().map(row => row.event).find(event => event.kind === "compaction-start"))
        .toMatchObject({ trigger })
    } finally {
      await session.close()
    }
  },
)

it("publishes the pressure start before a pending summary callback settles", async () => {
  const registry = new ModelRegistry()
  let completeSummary!: () => void
  const pendingSummary = new Promise<void>(resolve => { completeSummary = resolve })
  let summaryFinished = false
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      const last = options.messages.at(-1)
      const summary = last?.source.kind === "app" && last.source.producer === "agent-compaction"
      if (summary) {
        await pendingSummary
        summaryFinished = true
      }
      yield {
        type: "text-delta",
        index: 0,
        text: summary ? "A checked summary." : "Observation. ".repeat(240),
      }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "streamed-maintenance", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the audit.",
    compaction: { auto: true, compactionRetries: 0, maxInputTokens: 250, retainTokens: 40 },
  }).createSession({ registry })
  try {
    await session.run("Record all the input.")
    const stream = session.stream("Summarize what was checked.")
    const maintenance: string[] = []
    for await (const event of stream) {
      if (event.type === "compaction-start") {
        expect(summaryFinished).toBe(false)
        maintenance.push(event.type)
        completeSummary()
      }
      if (event.type === "compaction-end") maintenance.push(event.type)
    }
    await stream.result
    expect(maintenance).toEqual(["compaction-start", "compaction-end"])
  } finally {
    completeSummary()
    await session.close()
  }
})
