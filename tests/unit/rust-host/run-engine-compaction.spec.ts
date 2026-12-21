import { compactedJournal } from "./run-engine-reference.ts"
import { afterEach, expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

const runtime = requireRustRuntime()
const carrier = runtime as typeof runtime & { AgentSessionEngine: new (config: string) => object }
const SessionEngine = carrier.AgentSessionEngine
afterEach(() => {
  carrier.AgentSessionEngine = SessionEngine
})

it("compacts the owned journal and restores its replacement surface", async () => {
  async function run() {
    let starts = 0
    carrier.AgentSessionEngine = new Proxy(SessionEngine, {
      construct(target, args, derived) {
        starts++
        return Reflect.construct(target, args, derived)
      },
    })
    const registry = new ModelRegistry()
    const summaries: unknown[] = []
    registry.registerAdapter(["offline"], new class extends ModelAdapter {
      override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
        const summary = options.messages.at(-1)?.source
        if (summary?.kind === "app" && summary.producer === "agent-compaction") {
          summaries.push(options.messages.map(message => [message.role, message.content]))
          yield { type: "text-delta", index: 0, text: "A checked summary." }
        } else {
          yield { type: "text-delta", index: 0, text: "Observation from the audit. ".repeat(100) }
        }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }())
    const definition = defineAgent({
      id: "manual-checkpoint", provider: "offline", model: "gpt-6-luna", mode: "basic",
      instructions: "Check the audit.", compaction: { auto: false, maxOverflowRetries: 0, maxInputTokens: 200, retainTokens: 64 },
    })
    const session = definition.createSession({ registry })
    try {
      for (const input of ["Record the first finding.", "Record the second finding.", "Record the last finding."]) {
        await session.run(input)
      }
      const result = await session.compact()
      expect(result?.summary).toBe("A checked summary.")
      const snapshot = session.snapshot()
      const resumed = definition.resumeSession({ registry, snapshot })
      try {
        expect(resumed.snapshot().history).toEqual(snapshot.history)
        expect(resumed.history.messages()).toEqual(session.history.messages())
      } finally {
        await resumed.close()
      }
      expect(starts).toBe(2)
      return {
        selected: result?.shadowedSeqs,
        estimated: [result?.estimatedTokensBefore, result?.estimatedTokensAfter],
        forms: session.history.entries().map(entry => [entry.event.kind, entry.surfaceOp]),
        summaries,
      }
    } finally {
      await session.close()
    }
  }
  expect(await run()).toEqual(compactedJournal)
})
