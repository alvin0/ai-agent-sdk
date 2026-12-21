import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it.each([false, true])("times out a user hook with cooperative=%s", async cooperative => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      throw new Error("A timed-out hook must block the model request")
    }
  }())
  const session = defineAgent({
    id: "owned-hook-timing", provider: "offline", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the fixture.", compaction: false,
  }).createSession({
    registry, runtimeLimits: { hookTimeoutMs: 20, hookTeardownTimeoutMs: 40 },
    hooks: {
      beforeStep({ signal }) {
        return new Promise<{ kind: "proceed" }>(resolve => {
          if (cooperative) signal.addEventListener("abort", () => resolve({ kind: "proceed" }), { once: true })
        })
      },
    },
  })
  try {
    await expect(session.run("Check.")).rejects.toMatchObject({
      code: cooperative ? "HOOK_TIMEOUT" : "HOOK_TEARDOWN_TIMEOUT",
    })
  } finally {
    await session.close()
  }
})
