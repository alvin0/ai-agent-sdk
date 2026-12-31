import { AgentSession } from "../../../packages/core/src/agent/define/session.ts"
import { AgentTeam, defineAgent } from "../../../packages/core/src/agent/index.ts"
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
    const rows = JSON.parse(finish.mock.results[0]!.value).value
    expect(rows).toHaveLength(3)
    for (const [slot, { value }] of rows) {
      expect(value.launch.slot).toBe(slot)
      expect(value.settlement.action.key).toBe("ready")
    }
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

it("retains every managed team and collaboration method signature from rb2", () => {
  const { team } = fixture({ collaboration: { maxPeerTurnsPerPair: 1 } })
  const signatures = (value: object) => Object.fromEntries(Object.entries(value)
    .filter(([, fn]) => typeof fn === "function")
    .map(([key, fn]) => [key, [fn.name, fn.length]]))
  expect(signatures(team.team)).toEqual({
    dispose: ["dispose", 1], members: ["members", 0], snapshot: ["snapshot", 0],
    messages: ["messages", 0], subscribe: ["subscribe", 1], whenIdle: ["whenIdle", 2],
    sendMessage: ["sendMessage", 1], followup: ["followup", 4], toolsFor: ["toolsFor", 3],
    markPending: ["markPending", 2], wake: ["wake", 1], beginWait: ["beginWait", 2], notifySteer: ["notifySteer", 1],
    recordOutcome: ["recordOutcome", 0], linkAgent: ["linkAgent", 1], attach: ["attach", 2],
    detach: ["detach", 1], instructionsFor: ["instructionsFor", 1], cancel: ["cancel", 2],
  })
  expect(signatures(team.collaboration!)).toEqual({
    toolsFor: ["collaborationTools", 2], attach: ["attach", 2], instructionsFor: ["instructionsFor", 1],
    send: ["send", 3], whenMembersIdle: ["whenMembersIdle", 1], whenQuiet: ["whenQuiet", 1],
  })
})

it("preserves the local input name in invalid send errors", async () => {
  const { team } = fixture()
  await expect(team.team.sendMessage(undefined as never)).rejects.toMatchObject({
    name: "TypeError", message: "Cannot destructure property 'signal' of 'input' as it is undefined.",
  })
})

it("closes a prepared worker when its outcome getter fails", async () => {
  const failure = new Error("outcome")
  const source = defineAgent({ id: "audit", provider: "test", model: "scripted", instructions: "Verify." })
  const definition = { ...source }
  let reads = 0
  Object.defineProperty(definition, "id", { enumerable: false, get() {
    if (++reads === 2) throw failure
    return source.id
  } })
  const { team } = fixture({ workerFactory: () => definition })
  const close = vi.spyOn(AgentSession.prototype, "close")
  try {
    await expect(team.spawn({ name: "audit", task: "Verify.", context: "fresh" })).rejects.toBe(failure)
    expect(reads).toBe(2)
    expect(close).toHaveBeenCalledTimes(1)
    expect(close.mock.contexts[0]).not.toBe(team.lead)
  } finally { close.mockRestore() }
})

it("looks up lead.createSession before reading the lead hook layers", () => {
  const calls: string[] = []
  const source = defineAgent({ id: "lead", provider: "test", model: "scripted", instructions: "Lead." })
  const lead = new Proxy(source, { get(target, key, receiver) {
    if (key === "createSession") calls.push("createSession")
    return Reflect.get(target, key, receiver)
  } })
  const hooks = new Proxy([{}], { get(target, key, receiver) {
    if (key === "0") calls.push("hooks")
    return Reflect.get(target, key, receiver)
  } })
  fixture({ lead, lifecycleHooks: hooks })
  expect(calls).toContain("createSession")
  expect(calls.indexOf("hooks")).toBeGreaterThan(calls.indexOf("createSession"))
})

it("keeps caller-owned collaboration instructions intact", () => {
  const shared = new AgentTeam()
  const custom = Object.freeze(function customInstructions() { return "custom" })
  Object.defineProperty(shared, "instructionsFor", { value: custom })
  const { team } = fixture({ team: shared, collaboration: { maxPeerTurnsPerPair: 1 } })
  expect(team.collaboration!.instructionsFor).toBe(custom)
  expect([custom.name, custom.length]).toEqual(["customInstructions", 0])
})

it("uses the engine's lead redirect for a specialty on an otherwise reusable template", async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & { TeamSessionEngine: new () => TeamEngine }
  const finish = vi.spyOn(runtime.TeamSessionEngine.prototype, "finishWorkerSetups")
  async function run(forceLead: boolean) {
    finish.mockClear()
    const { adapter, team } = fixture(forceLead ? { leadSessionOptions: {} } : {})
    const events: string[] = []
    const unsubscribe = team.team.subscribe(event => events.push(event.type))
    try {
      await team.spawn({ name: "a", task: "Inspect.", specialty: "security" })
      await vi.waitFor(() => expect(adapter.workers.has("a")).toBe(true))
      const request = adapter.workers.get("a")!
      adapter.finishes.get("a")!.resolve()
      await team.awaitWorker("a")
      const packet = finish.mock.calls[0]?.[0]
      if (typeof packet !== "string") throw new Error("Expected serialized setup receipt")
      const [{ outcome, drive, member }] = JSON.parse(packet)
      const [[slot, { value }]] = JSON.parse(finish.mock.results[0]!.value).value
      expect(slot).toBe(member)
      expect(value.launch).toMatchObject({ slot, source: "lead", callableOnly: drive.mode === "basic" })
      const { conversationId, ...configured } = outcome
      expect(conversationId).toMatch(/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i)
      expect(conversationId).toBe(team.team.members().find(worker => worker.name === "a")?.conversationId)
      const { initializedAt: _at, ...config } = configured.config
      const { first: _ids, ...facts } = drive
      const messages = JSON.stringify(request.messages).replace(/[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}/gi, "<id>")
      return { drive: facts, outcome: { ...configured, config }, events, messages, system: request.system,
        provider: request.provider, model: request.model, tools: request.tools?.map(t => t.name) }
    } finally {
      unsubscribe()
      await team.dispose()
    }
  }
  // An empty lead session options object selects the original lead path at admission.
  const reference = await run(true)
  expect(reference.system).toContain("Solve it. Your specialization is: security.")
  expect(reference.drive.instructions).toBe(43)
  expect(reference.outcome).toMatchObject({ kind: "configured", agentId: "a" })
  expect(await run(false)).toEqual(reference)
})

it("keeps concurrent rejections separate when two teams reserve the same worker slot", async () => {
  const first = gate()
  const second = gate()
  const open = (pending: Promise<void>, error: Error) => fixture({
    async workerSessionOptionsFactory() {
      await pending
      throw error
    },
  }).team
  const request = { name: "audit", task: "Verify.", context: "fresh" } as const
  const leftError = new Error("left")
  const rightError = new Error("right")
  const left = open(first.promise, leftError)
  const right = open(second.promise, rightError)
  const a = expect(left.spawn(request)).rejects.toBe(leftError)
  const b = expect(right.spawn(request)).rejects.toBe(rightError)
  second.resolve()
  await b
  first.resolve()
  await a
})
