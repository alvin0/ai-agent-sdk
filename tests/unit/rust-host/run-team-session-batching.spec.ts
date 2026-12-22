import { expect, it, vi } from "vitest"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { teamSessionPorts, type TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { driveRunSession, type SessionStart } from "../../../packages/core/src/internal/rust-host/run-host-executor.ts"
import { runEffects } from "../../../packages/core/src/internal/rust-host/run-engine-effects.ts"
import { ModelAdapter } from "../../../packages/core/src/contract/adapter.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"
import { runSpanId, runTraceId } from "../../../packages/core/src/internal/rust-host/run-entropy.ts"

it("dispatches a ready wave together and lets a completed team member continue", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { TeamSessionEngine: new () => TeamEngine }
  const engine = new binding.TeamSessionEngine()
  const apply = vi.spyOn(engine, "apply")
  const admit = vi.spyOn(engine, "admit")
  const team = teamSessionPorts(engine)
  const config = { provider: "offline", model: "gpt-6-luna", maxParallel: 2, tools: [] }
  team.admit([{ member: 1, config }, { member: 2, config }])
  expect(admit).toHaveBeenCalledTimes(1)
  expect(engine.hasMember(1)).toBe(true)
  expect(() => team.port(3)).toThrow("Unknown team member")
  const first = team.port(1)
  const second = team.port(2)
  const stamp = { at: "2026-01-01T00:00:00.000Z", monotonicMs: 40 }
  const start = (input: string): SessionStart => ({
    input, runId: runTraceId(), traceId: runTraceId(), reportTraceId: runTraceId(), spanId: runSpanId(), stamp,
  })
  try {
    const [slow, fast] = await Promise.all([first.start(start("Slow input.")), second.start(start("Fast input."))])
    expect(apply).toHaveBeenCalledTimes(1)
    expect(slow.step.effects[0]?.kind).toBe("model")
    expect(fast.step.effects[0]?.kind).toBe("model")
    const id = fast.step.effects[0]?.id
    expect(id).toBeDefined()
    if (id === undefined) throw new Error("Missing issued model effect")
    const completed = await second.resume({ stamp, replies: [{
      kind: "model", id, eof: true, chunks: [
        { type: "text-delta", index: 0, text: "Fast response." },
        { type: "finish", reason: { kind: "stop" } },
      ],
    }] })
    expect(completed.response?.text).toBe("Fast response.")
    const followup = await second.start(start("Next input."))
    expect(followup.step.effects[0]).toMatchObject({ kind: "model", messages: expect.arrayContaining([
      expect.objectContaining({ content: [expect.objectContaining({ text: "Fast response." })] }),
    ]) })
    expect(apply).toHaveBeenCalledTimes(3)
    await Promise.all([first.abort({ stamp }), second.abort({ stamp })])
    expect(apply).toHaveBeenCalledTimes(4)
  } finally {
    team.free()
  }
})

it("does not consume a different member's reply when a batch contains an invalid effect id", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { TeamSessionEngine: new () => TeamEngine }
  const engine = new binding.TeamSessionEngine()
  const team = teamSessionPorts(engine)
  const config = { provider: "offline", model: "gpt-6-luna", maxParallel: 2, tools: [] }
  team.admit([{ member: 11, config }, { member: 12, config }])
  const first = team.port(11)
  const second = team.port(12)
  const stamp = { at: "2026-01-01T00:00:00.000Z", monotonicMs: 40 }
  const start = (input: string): SessionStart => ({
    input, runId: runTraceId(), traceId: runTraceId(), reportTraceId: runTraceId(), stamp,
  })
  const reply = (id: number, text: string) => ({
    stamp, replies: [{
      kind: "model" as const, id, eof: true, chunks: [
        { type: "text-delta" as const, index: 0, text },
        { type: "finish" as const, reason: { kind: "stop" as const } },
      ],
    }],
  })
  try {
    const [opening, other] = await Promise.all([first.start(start("First")), second.start(start("Second"))])
    const firstId = opening.step.effects[0]!.id
    const secondId = other.step.effects[0]!.id
    const rejected = await Promise.allSettled([
      first.resume(reply(firstId, "First receipt")),
      second.resume(reply(secondId + 1, "Wrong receipt")),
    ])
    expect(rejected.map(result => result.status)).toEqual(["rejected", "rejected"])
    const [accepted, next] = await Promise.all([
      first.resume(reply(firstId, "First receipt")),
      second.resume(reply(secondId, "Second receipt")),
    ])
    expect([accepted.response?.text, next.response?.text]).toEqual(["First receipt", "Second receipt"])
  } finally {
    team.free()
  }
})

it("runs three member rounds through the shared session effect driver", async () => {
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { TeamSessionEngine: new () => TeamEngine }
  const engine = new binding.TeamSessionEngine()
  const apply = vi.spyOn(engine, "apply")
  const team = teamSessionPorts(engine)
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      const first = request.messages[0]?.content[0]
      yield { type: "text-delta", index: 0, text: first?.type === "text" ? first.text + " checked." : "Missing input." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const config = { provider: "offline", model: "gpt-6-luna", maxParallel: Number.MAX_SAFE_INTEGER, tools: [] }
  const members = [22, 23, 24]
  team.admit(members.map(member => ({ member, config })))
  const signal = new AbortController().signal
  const stamp = { at: "2026-01-01T00:00:00.000Z", monotonicMs: 40 }
  try {
    const rounds = await Promise.all(members.map(async member => {
      const effects = runEffects(registry, { provider: config.provider, model: config.model, signal }, [])
      try {
        return await driveRunSession(team.port(member), {
          input: `Member ${member}`, runId: runTraceId(), traceId: runTraceId(), reportTraceId: runTraceId(), stamp,
        }, effects, () => {})
      } finally {
        await effects.close()
      }
    }))
    expect(rounds.map(run => run.response.text)).toEqual(members.map(member => `Member ${member} checked.`))
    expect(JSON.parse(apply.mock.calls[0]![0])).toHaveLength(3)
    expect(apply.mock.calls.length).toBeLessThanOrEqual(4)
  } finally {
    team.free()
  }
})

it("routes a retained drive through its own team's current lease", async () => {
  function fixture() {
    const engine = {
      admitWorker: () => JSON.stringify({ member: 1 }),
      member: () => ({}),
      driveBusy: () => false,
      acquireDrive: () => true,
      releaseDrive: vi.fn(),
      clear: vi.fn(),
      apply: vi.fn(() => JSON.stringify({ members: [[1, { settled: true }]] })),
    }
    const team = teamSessionPorts(engine as unknown as TeamEngine)
    const { drive } = team.admitWorker({})
    return { team, engine, start: () => drive({} as never, {} as never, vi.fn()) }
  }
  const a = fixture()
  const b = fixture()
  a.team.free()
  await expect(a.start()).rejects.toThrow("Member is unavailable or already has a run command")
  expect(a.engine.apply).not.toHaveBeenCalled()
  expect(a.engine.releaseDrive).toHaveBeenCalledExactlyOnceWith(1)
  try {
    await expect(b.start()).resolves.toBeUndefined()
    expect(b.engine.apply).toHaveBeenCalledOnce()
    expect(b.engine.releaseDrive).toHaveBeenCalledExactlyOnceWith(1)
  } finally {
    b.team.free()
  }
})
