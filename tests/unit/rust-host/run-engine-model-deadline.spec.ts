import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, type AgentRuntimeLimits } from "@alvin0/ai-agent-sdk-core/agent"

const cases: { limits: AgentRuntimeLimits; message: string }[] = [
  { limits: { modelIdleTimeoutMs: 30 }, message: "model stream sent no data for 30ms" },
  { limits: { modelTimeoutMs: 30, modelIdleTimeoutMs: 300 }, message: "model stream exceeded 30ms" },
]

function stalledSession(runtimeLimits?: AgentRuntimeLimits) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream({ signal }: GenerateOptions): AsyncGenerator<StreamChunk> {
      if (signal === undefined) throw new Error("Missing model cancellation signal")
      if (!signal.aborted) {
        await new Promise<void>(resolve => signal.addEventListener("abort", () => resolve(), { once: true }))
      }
    }
  }())
  return defineAgent({
    id: "model-deadline", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({ registry, ...(runtimeLimits === undefined ? {} : { runtimeLimits }) })
}

it.each(cases)("classifies a stalled model stream with the selected runtime limit", async ({ limits, message }) => {
  const session = stalledSession(limits)
  try {
    const response = await session.run("Check.")
    expect(response.outcome.reason).toMatchObject({ kind: "error", failure: { code: "MODEL_TIMEOUT", message } })
  } finally {
    await session.close()
  }
})

it("retains the default ten-minute idle timeout", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] })
  const session = stalledSession()
  try {
    const running = session.run("Check.")
    await vi.advanceTimersByTimeAsync(0)
    await vi.advanceTimersByTimeAsync(600_000)
    const result = await running
    expect(result.outcome.reason).toMatchObject({
      kind: "error", failure: { code: "MODEL_TIMEOUT", message: "model stream sent no data for 600000ms" },
    })
  } finally {
    vi.useRealTimers()
    await session.close()
  }
})
