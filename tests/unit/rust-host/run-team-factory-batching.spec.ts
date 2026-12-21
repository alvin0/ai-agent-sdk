import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import { expect, it, vi } from "vitest"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import type { TeamEngine } from "../../../packages/core/src/internal/rust-host/run-team-sessions.ts"
import { execute, fixture, gate, notices, tasks } from "../helpers/team-batch-fixture.ts"

const compaction = { compaction: false } as const

it("uses one setup request and one receipt batch for three concurrent factories", async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { TeamSessionEngine: new () => TeamEngine }
  const begin = vi.spyOn(runtime.TeamSessionEngine.prototype, "beginWorkerSetups")
  const finish = vi.spyOn(runtime.TeamSessionEngine.prototype, "finishWorkerSetups")
  const callbacks = vi.fn(() => ({}))
  const { adapter, team } = fixture({
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    workerSessionOptionsFactory: callbacks,
  })
  const pending = execute(team, "spawn_agents", { tasks: tasks(), join: true })
  try {
    await vi.waitFor(() => expect(adapter.workers.size).toBe(3))
    expect(callbacks).toHaveBeenCalledTimes(3)
    expect(begin).toHaveBeenCalledTimes(1)
    expect(finish).toHaveBeenCalledTimes(1)
    const beginPacket = begin.mock.calls[0]?.[0]
    if (typeof beginPacket !== "string") throw new Error("Expected serialized begin packet")
    expect(JSON.parse(beginPacket)).toHaveLength(3)
    const finishPacket = finish.mock.calls[0]?.[0]
    if (typeof finishPacket !== "string") throw new Error("Expected serialized finish packet")
    expect(JSON.parse(finishPacket)).toHaveLength(3)
    for (const worker of adapter.finishes.values()) worker.resolve()
    const result = await pending
    expect(result.results).toEqual(["a", "b", "c"].map(name => ({
      target: name, status: "completed", result: `evidence/${name}/complete`,
    })))
    expect(notices(team)).toHaveLength(0)
  } finally {
    for (const worker of adapter.finishes.values()) worker.resolve()
    await team.dispose()
    await Promise.allSettled([pending])
  }
})

it("retains a fast report while a slower factory still owns a setup effect", async () => {
  const slow = gate()
  const { adapter, team } = fixture({
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    async workerSessionOptionsFactory(request) {
      if (request.name === "b") await slow.promise
      return {}
    },
  })
  const pending = execute(team, "spawn_agents", { tasks: tasks().slice(0, 2), join: true })
  try {
    await vi.waitFor(() => expect(adapter.workers.has("a")).toBe(true))
    expect(adapter.workers.has("b")).toBe(false)
    adapter.finishes.get("a")!.resolve()
    await team.awaitWorker("a")
    expect(notices(team)).toHaveLength(0)
    slow.resolve()
    await vi.waitFor(() => expect(adapter.workers.has("b")).toBe(true))
    adapter.finishes.get("b")!.resolve()
    expect((await pending).results).toEqual(["a", "b"].map(name => ({
      target: name, status: "completed", result: `evidence/${name}/complete`,
    })))
    expect(notices(team)).toHaveLength(0)
  } finally {
    slow.resolve()
    for (const worker of adapter.finishes.values()) worker.resolve()
    await team.dispose()
    await Promise.allSettled([pending])
  }
})

it("never starts a cancelled setup's model and gives its slot to the next host spawn", async () => {
  const setup = gate()
  const cancelled = new AbortController()
  const reason = new Error("stop setting up a")
  const configured: string[] = []
  const { adapter, team } = fixture({
    maxWorkers: 1,
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    async workerSessionOptionsFactory(request) {
      configured.push(request.name)
      if (request.name === "a") await setup.promise
      return {}
    },
  })
  const first = team.spawn({ name: "a", task: "First setup." }, cancelled.signal)
  const stopped = expect(first).rejects.toBe(reason)
  try {
    await vi.waitFor(() => expect(configured).toEqual(["a"]))
    cancelled.abort(reason)
    await stopped
    expect(adapter.workers.size).toBe(0)
    await team.spawn({ name: "b", task: "Use the returned slot." })
    await vi.waitFor(() => expect(adapter.workers.has("b")).toBe(true))
    setup.resolve()
    adapter.finishes.get("b")!.resolve()
    await expect(team.awaitWorker("b")).resolves.toMatchObject({ succeeded: true })
    expect([...adapter.workers.keys()]).toEqual(["b"])
  } finally {
    setup.resolve()
    for (const worker of adapter.finishes.values()) worker.resolve()
    await team.dispose()
    await Promise.allSettled([first])
  }
})

it("observes admission and release for actual FIFO activations", async () => {
  const accepted: string[] = []
  const requests: string[] = []
  const released: string[] = []
  const rejected: string[] = []
  const { adapter, team } = fixture({
    maxWorkers: 1,
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    autoLeadCoordination: false,
    team: { onEvent(event) {
      if (event.type !== "team-timeline") return
      switch (event.kind) {
        case "spawn-accepted": accepted.push(event.member); break
        case "spawn-requested": requests.push(event.member); break
        case "slot-released": released.push(event.member); break
        case "spawn-rejected": rejected.push(event.member); break
      }
    } },
  })
  try {
    await execute(team, "spawn_agents", { tasks: tasks() })
    await vi.waitFor(() => expect(adapter.workers.has("a")).toBe(true))
    expect(accepted).toEqual(["a"])
    expect(requests).toEqual(["a"])
    await team.dispose()
    expect(rejected).toEqual(["b", "c"])
    expect(released).toEqual(["a"])
  } finally {
    for (const worker of adapter.finishes.values()) worker.resolve()
    await team.dispose()
  }
})

it("observes refused setup and keeps follow-up tools hidden until a worker is admitted", async () => {
  const failures: string[] = []
  const rejections: string[] = []
  const { adapter, team } = fixture({
    leadSessionOptions: compaction,
    workerSessionOptions: compaction,
    autoLeadCoordination: false,
    workerSessionOptionsFactory() { throw new Error("setup refused") },
    team: { onEvent(event) {
      if (event.type !== "team-timeline") return
      if (event.kind === "spawn-failed") failures.push(event.code)
      if (event.kind === "spawn-rejected") rejections.push(event.reason)
    } },
  })
  try {
    const result = await execute(team, "spawn_agents", { tasks: tasks() })
    expect(result.workers.map((worker: { status: string }) => worker.status)).toEqual(["failed", "failed", "failed"])
    expect(result.guidance).toBeUndefined()
    expect(team.lead.effectiveCatalog()?.has("wait_agents")).toBe(false)
    expect(adapter.workers.size).toBe(0)
    expect(failures).toEqual(Array(3).fill("TEAM_SPAWN_SETUP_FAILED"))
    expect(rejections).toEqual(Array(3).fill("setup"))
  } finally {
    await team.dispose()
  }
})

it.each(["invalid", "duplicate", "capacity", "aborted"] as const)(
  "publishes %s batch refusals without starting a worker",
  async reason => {
    const rejected: string[] = []
    const { adapter, team } = fixture({
      maxWorkers: 1,
      maxQueued: reason === "capacity" ? 0 : 3,
      leadSessionOptions: compaction,
      workerSessionOptions: compaction,
      team: { onEvent(event) {
        if (event.type === "team-timeline" && event.kind === "spawn-rejected") rejected.push(event.reason)
      } },
    })
    const input = tasks().slice(0, 2).map(task => reason === "duplicate"
      ? { ...task, name: "same" }
      : reason === "invalid" ? { ...task, role: "undeclared" } : task)
    const cancel = new AbortController()
    if (reason === "aborted") cancel.abort(new Error("cancel the batch"))
    try {
      await expect(execute(team, "spawn_agents", { tasks: input }, cancel.signal)).rejects.toThrow()
      expect(rejected).toEqual([reason, reason])
      expect(adapter.workers.size).toBe(0)
      expect(team.workers()).toEqual([])
    } finally {
      await team.dispose()
    }
  },
)

it("uses the same request and receiver for both worker callbacks and rethrows the overlay error", async () => {
  const calls: unknown[][] = []
  const failure = new Error("overlay failure")
  const worker = defineAgent({ id: "audit", provider: "test", model: "gpt-6-luna", instructions: "Review." })
  const { team } = fixture({
    workerFactory(request) {
      calls.push([this, request])
      return worker
    },
    workerSessionOptionsFactory(request) {
      calls.push([this, request])
      throw failure
    },
  })
  await expect(team.spawn({ name: "audit", task: "Verify.", context: "fresh" })).rejects.toBe(failure)
  expect(calls).toHaveLength(2)
  expect(calls[1]![0]).toBe(calls[0]![0])
  expect(calls[1]![1]).toBe(calls[0]![1])
})

it("does not invoke the options callback when the worker source throws", async () => {
  const original = new Error("source failure")
  const overlay = vi.fn(() => ({}))
  const { team } = fixture({
    workerFactory() { throw original },
    workerSessionOptionsFactory: overlay,
  })
  await expect(team.spawn({ name: "audit", task: "Verify.", context: "fresh" })).rejects.toBe(original)
  expect(overlay).not.toHaveBeenCalled()
})
