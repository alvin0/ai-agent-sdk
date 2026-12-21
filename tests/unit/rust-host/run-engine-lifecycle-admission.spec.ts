import { describe, expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"

function fixture() {
  const requests: GenerateOptions[] = []
  const adapter = new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      yield { type: "text-delta", index: 0, text: "Done." }
      yield { type: "block-end", index: 0, block: { type: "text", text: "Done." } }
      yield { type: "usage", usage: { inputTokens: 2, outputTokens: 1, totalTokens: 3 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }()
  const registry = new ModelRegistry()
  registry.registerAdapter(["fixture", "other"], adapter)
  const owner = defineAgent({
    id: "lifecycle-admission", provider: "fixture", model: "gpt-6-luna", mode: "basic",
    instructions: "Respond to the prompt.", compaction: false,
  })
  return { owner, requests, registry }
}

describe("Rust-owned lifecycle admission", () => {
  it("applies a retained rewrite once and keeps an admitted prompt for the next run", async () => {
    const { owner, requests, registry } = fixture()
    const inspect = vi.fn(({ prompt }: { prompt: string }) => ({ updatedPrompt: "Clean " + prompt }))
    const startup = vi.fn(() => ({ additionalContext: "Admitted context" }))
    const session = owner.createSession({
      registry,
      lifecycleHooks: { SessionStart: [{ handler: startup }], UserPromptSubmit: [{ handler: inspect }] },
    })
    try {
      session.inject("queued")
      await expect(session.run("submitted")).resolves.toMatchObject({ text: "Done." })
      await expect(session.run("follow-up")).resolves.toMatchObject({ text: "Done." })
      expect(startup).toHaveBeenCalledOnce()
      expect(inspect.mock.calls.map(([input]) => input.prompt)).toEqual(["queued", "submitted", "follow-up"])
      expect(JSON.stringify(requests.at(0)?.messages)).toContain("Admitted context")
      expect(JSON.stringify(requests.at(0)?.messages)).toContain("Clean queued")
      expect(JSON.stringify(requests.at(1)?.messages).match(/Admitted context/g)).toHaveLength(1)
      expect(JSON.stringify(session.history.surface()).match(/Admitted context/g)).toHaveLength(1)
      expect(JSON.stringify(requests.at(1)?.messages)).toContain("Clean submitted")
      expect(JSON.stringify(requests.at(1)?.messages)).not.toContain("Clean Clean")
    } finally {
      await session.close()
    }
  })

  it("applies prompt hooks to input injected between model calls", async () => {
    const { owner } = fixture()
    const registry = new ModelRegistry()
    const requests: GenerateOptions[] = []
    registry.registerAdapter(["fixture"], new class extends ModelAdapter {
      override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
        requests.push(options)
        if (requests.length === 1) {
          yield { type: "block-end", index: 0, block: {
            type: "tool-call", id: ToolCallId("inspect"), name: "inspect", arguments: "{}",
          } }
          yield { type: "finish", reason: { kind: "tool-calls" } }
        } else {
          yield { type: "block-end", index: 0, block: { type: "text", text: "Done." } }
          yield { type: "finish", reason: { kind: "stop" } }
        }
      }
    }())
    const observe = vi.fn(({ prompt }: { prompt: string }) => ({ updatedPrompt: "Clean " + prompt }))
    const tool = defineTool({
      name: "inspect", description: "Inspect an offline row.", parameters: { type: "object" },
      execute: () => {
        session.inject("while executing")
        return "inspected"
      },
    })
    const session = owner.createSession({
      registry, tools: [tool], lifecycleHooks: { UserPromptSubmit: [{ handler: observe }] },
    })
    try {
      await expect(session.run("submitted")).resolves.toMatchObject({ text: "Done." })
      expect(observe.mock.calls.map(([args]) => args.prompt)).toEqual(["submitted", "while executing"])
      expect(JSON.stringify(requests[1]?.messages)).toContain("Clean while executing")
      expect(JSON.stringify(session.history.surface())).toContain("Clean while executing")
    } finally {
      await session.close()
    }
  })

  it("inspects input injected during startup before the submitted prompt", async () => {
    const { owner, requests, registry } = fixture()
    const inspect = vi.fn(({ prompt }: { prompt: string }) => ({ updatedPrompt: "Clean " + prompt }))
    const session = owner.createSession({
      registry,
      lifecycleHooks: {
        SessionStart: [{ handler: () => { session.inject("startup input") } }],
        UserPromptSubmit: [{ handler: inspect }],
      },
    })
    try {
      await expect(session.run("submitted")).resolves.toMatchObject({ text: "Done." })
      expect(inspect.mock.calls.map(([input]) => input.prompt)).toEqual(["startup input", "submitted"])
      expect(JSON.stringify(requests.at(0)?.messages)).toContain("Clean startup input")
    } finally {
      await session.close()
    }
  })

  it("retains accepted stored rewrites if a later prompt blocks admission", async () => {
    const { owner, requests, registry } = fixture()
    const inspect = vi.fn(({ prompt }: { prompt: string }) => prompt === "blocked"
      ? { decision: "block" as const, reason: "Review this input" }
      : { updatedPrompt: "Clean " + prompt })
    const session = owner.createSession({ registry, lifecycleHooks: { UserPromptSubmit: [{ handler: inspect }] } })
    try {
      session.inject("queued")
      await expect(session.run("blocked")).rejects.toMatchObject({ code: "LIFECYCLE_HOOK_STOP" })
      expect(requests).toHaveLength(0)
      expect(JSON.stringify(session.history.surface())).toContain("Clean queued")
      await expect(session.run("retry")).resolves.toMatchObject({ text: "Done." })
      expect(inspect.mock.calls.map(([input]) => input.prompt)).toEqual(["queued", "blocked", "retry"])
    } finally {
      await session.close()
    }
  })

  it("ends each started scope once across reset and concurrent close", async () => {
    const { owner, registry } = fixture()
    const started = vi.fn()
    const ended: string[] = []
    let allowClose!: () => void
    const closing = new Promise<void>(resolve => { allowClose = resolve })
    const session = owner.createSession({
      registry, lifecycleHooks: {
        SessionStart: [{ handler: started }],
        SessionEnd: [{ handler: ({ reason }) => {
          ended.push(reason)
          return reason === "close" ? closing : undefined
        } }],
      },
    })
    try {
      await session.run("first")
      session.reset()
      await session.run("after reset")
      const a = session.close()
      const b = session.close()
      allowClose()
      await Promise.all([a, b])
      expect(started).toHaveBeenCalledTimes(2)
      expect(ended).toEqual(["reset", "close"])
    } finally {
      allowClose()
      await session.close()
    }
  })

  it("preserves the admitted route when a hook denies a provider change", async () => {
    const { owner, requests, registry } = fixture()
    const deny = vi.fn(() => ({ decision: "deny" as const }))
    const end = vi.fn()
    const session = owner.createSession({
      registry, lifecycleHooks: { PreModelSwitch: [{ handler: deny }], SessionEnd: [{ handler: end }] },
    })
    try {
      await session.run("start")
      await expect(session.run("rejected / model route prompt", { model: { provider: "other", model: "gpt-6-luna" } }))
        .rejects.toMatchObject({ code: "LIFECYCLE_MODEL_SWITCH_DENIED" })
      await session.run("retry")
      expect(deny).toHaveBeenCalledOnce()
      expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: "error" }))
      expect(requests.map(request => request.provider)).toEqual(["fixture", "fixture"])
      expect(JSON.stringify(requests[1]?.messages)).not.toContain("rejected / model route prompt")
    } finally {
      await session.close()
    }
  })

  it("reports turn-hook teardown when Stop ignores its shared cancellation signal", async () => {
    const { owner, requests, registry } = fixture()
    let finish!: () => void
    const held = new Promise<void>(resolve => { finish = resolve })
    const callback = vi.fn(() => held)
    const session = owner.createSession({
      registry, runtimeLimits: { hookTimeoutMs: 25, hookTeardownTimeoutMs: 20 },
      lifecycleHooks: { Stop: [{ timeoutMs: 2_000, handler: callback }] },
    })
    try {
      await expect(session.run("Finish.")).rejects.toMatchObject({ code: "HOOK_TEARDOWN_TIMEOUT" })
      expect(callback).toHaveBeenCalledOnce()
      expect(requests).toHaveLength(1)
    } finally {
      finish()
      await session.close()
    }
  })

  it("keeps the tool and model capabilities idle when a prompt hook stops the run", async () => {
    const { owner, requests, registry } = fixture()
    const session = owner.createSession({
      registry,
      lifecycleHooks: { UserPromptSubmit: [{ handler: () => ({ continue: false, stopReason: "Stop before work" }) }] },
    })
    try {
      await expect(session.run("blocked")).rejects.toMatchObject({
        code: "LIFECYCLE_HOOK_STOP", message: "Stop before work",
      })
      expect(requests).toHaveLength(0)
      expect(session.hasUnansweredInput()).toBe(false)
    } finally {
      await session.close()
    }
  })
})
