import { describe, expect, it, vi } from "vitest"
import { applyEffects } from "../../../packages/core/src/internal/rust-host/run-effect-driver.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

type Step = {
  effects: Array<{ id: number; kind: string; call?: { callId: string } }>
  done: { reason: { kind: string }; steps: number; toolCalls: number } | null
}

interface BindingRun {
  start(): string
  resume(completions: string): string
  free?(): void
}

function open(parallel: number): BindingRun {
  const runtime = requireRustRuntime()
  const { AgentRunEngine } = runtime as typeof runtime & {
    AgentRunEngine: new (config: string) => BindingRun
  }
  return new AgentRunEngine(JSON.stringify({
    provider: "offline", model: "gpt-6-luna", traceId: "trace",
    turn: 1, maxParallel: parallel, tools: ["lookup"], history: [],
  }))
}

function decode(step: string): Step {
  return JSON.parse(step) as Step
}

describe("run engine boundary", () => {
  it.each([1, 5, 32])("resumes once for a wave of %i tool completions", async count => {
    const engine = open(count)
    const resume = vi.fn(engine.resume.bind(engine))
    try {
      const model = decode(engine.start()).effects[0]
      if (model === undefined) throw new Error("expected a model effect")
      const chunks = Array.from({ length: count }, (_, index) => ({
        type: "block-end", index,
        block: { type: "tool-call", id: String(index), name: "lookup", arguments: "{}" },
      }))
      const calls = decode(resume(JSON.stringify([{
        kind: "model", id: model.id, eof: true,
        chunks: [...chunks, { type: "finish", reason: { kind: "tool-calls" } }],
      }]))).effects
      expect(calls.map(call => call.call?.callId)).toEqual(Array.from({ length: count }, (_, index) => String(index)))
      const controller = new AbortController()
      const applied = await applyEffects(controller.signal, calls, async call => ({
        kind: "tool", id: call.id, result: { value: call.call?.callId },
      }), replies => {
        if (replies === undefined) throw new Error("tool batch was interrupted")
        return decode(resume(JSON.stringify(replies)))
      })
      expect(resume).toHaveBeenCalledTimes(2)
      const modelAgain = applied.effects[0]
      if (modelAgain === undefined) throw new Error("expected a second model effect")
      const terminal = decode(resume(JSON.stringify([{
        kind: "model", id: modelAgain.id, eof: true,
        chunks: [{ type: "finish", reason: { kind: "stop" } }],
      }])))
      expect(terminal.done).toMatchObject({ reason: { kind: "completed" }, steps: 2, toolCalls: count })
      expect(resume).toHaveBeenCalledTimes(3)
    } finally {
      engine.free?.()
    }
  })
})
