import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

it.each(["fail", "estimate", "estimated-invalid"] as const)("applies the %s usage policy before executing tools", async behavior => {
  let modelCalls = 0
  let toolCalls = 0
  let estimatorCalls = 0
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (++modelCalls === 1) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("verify-request"), name: "verify", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "text-delta", index: 0, text: "Checked." }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }())
  const session = defineAgent({
    id: "usage-effects", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false,
    tools: [defineTool({
      name: "verify", description: "Verify the written record.", parameters: { type: "object" },
      execute: () => { toolCalls++; return "Checked" },
    })],
  }).createSession({
    registry,
    usagePolicy: behavior === "fail" ? { onMissing: "fail" } : {
      onMissing: "estimate",
      estimator: {
        id: "offline-estimator",
        estimate(input) {
          estimatorCalls++
          expect(Object.keys(input).sort()).toEqual([
            "model", "modelCallId", "provider", "report", "request", "runId", "signal",
          ])
          return { inputTokens: behavior === "estimate" ? 8 : -1, outputTokens: 2, totalTokens: 10 }
        },
      },
    },
  })
  try {
    if (behavior === "estimate") {
      const result = await session.run("Check the fixture.")
      expect(result.text).toBe("Checked.")
      expect(modelCalls).toBe(2)
      expect(toolCalls).toBe(1)
      expect(estimatorCalls).toBe(2)
      expect(result.report.modelCalls.map(call => ({
        coverage: call.coverage, authoritative: call.authoritative, estimated: call.estimated,
      }))).toEqual(Array.from({ length: 2 }, () => ({
        coverage: "estimated", authoritative: false, estimated: { inputTokens: 8, outputTokens: 2, totalTokens: 10 },
      })))
    } else {
      await expect(session.run("Check the fixture.")).rejects.toMatchObject({
        code: "USAGE_REQUIRED", report: { status: "error" },
      })
      expect(toolCalls).toBe(0)
      expect(modelCalls).toBe(1)
      expect(estimatorCalls).toBe(behavior === "fail" ? 0 : 1)
      expect(session.history.entries().map(entry => entry.event.kind)).toEqual([
        "user", "assistant", "tool-call", "tool-result",
      ])
    }
  } finally {
    await session.close()
  }
})

it("preserves the provider failure when required usage suppresses a retry", async () => {
  let modelCalls = 0
  let retries = 0
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      modelCalls++
      yield { type: "text-delta", index: 0, text: "Partial progress." }
      yield { type: "finish", reason: { kind: "error", failure: { code: "SERVER", message: "Fixture provider error" } } }
    }
  }())
  const session = defineAgent({
    id: "usage-failed-model", mode: "basic", provider: "offline", model: "gpt-6-luna",
    instructions: "Check the fixture.", compaction: false, maxTurns: 1,
  }).createSession({
    registry,
    usagePolicy: { onMissing: "fail" },
    hooks: { onRequestError: () => { retries++; return "retry" } },
  })
  try {
    const result = await session.run("Check the fixture.")
    expect(result).toMatchObject({
      text: "Partial progress.",
      outcome: { reason: { kind: "error", failure: { code: "SERVER", message: "Fixture provider error" } } },
      report: { status: "error" },
    })
    expect(modelCalls).toBe(1)
    expect(retries).toBe(0)
    expect(session.history.entries().map(row => row.event.kind)).toEqual(["user", "assistant"])
  } finally {
    await session.close()
  }
})
