import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { createManagedAgentTeam, defineAgent, type AgentSession,
} from "../../../packages/core/src/agent/index.ts"

// A message can start a run of the lead, of a worker or of an attached session.
// The team owns such a run: it has the deadline of the team, and nobody waits for its result.
class Model extends ModelAdapter {
  readonly calls: string[] = []
  readonly #spawns: boolean
  readonly #waits: ReadonlySet<string>

  constructor(spawns: boolean, waits: readonly string[]) {
    super()
    this.#spawns = spawns
    this.#waits = new Set(waits)
  }

  override async *stream({ system = "", signal }: GenerateOptions): AsyncGenerator<StreamChunk> {
    const role = ["Lead.", "Peer."].find(text => system.includes(text)) ?? "Work."
    const call = `${role}${this.calls.filter(name => name.startsWith(role)).length + 1}`
    this.calls.push(call)
    if (this.#waits.has(call)) await new Promise((_, reject) => {
      signal?.addEventListener("abort", () => { reject(signal.reason as Error) })
    })
    if (this.#spawns && call === "Lead.1") {
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("spawn"), name: "spawn_agent", arguments: '{"task":"Check."}',
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: call }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

function deferred() {
  let resolve = () => undefined as void
  const promise = new Promise<void>(done => { resolve = done })
  return { promise, resolve: () => { resolve() } }
}

type Listener = (type: string, member: string) => unknown

function open({ spawns = false, waits = [] as string[], operationTimeoutMs = undefined as number | undefined,
  listener = (() => undefined) as Listener } = {}) {
  const registry = new ModelRegistry()
  const model = new Model(spawns, waits)
  registry.registerAdapter(["offline"], model)
  const define = (id: string, instructions: string) => defineAgent({
    id, provider: "offline", model: "gpt-6-luna", mode: "basic", instructions, compaction: false,
  })
  const log: string[] = []
  const team = createManagedAgentTeam({
    registry, lead: define("lead", "Lead."), workerTemplate: define("worker", "Work."), delegationMode: "proactive",
    team: {
      ...(operationTimeoutMs && { operationTimeoutMs }),
      onEvent(event) {
        if (!event.type.startsWith("member-run") || !("member" in event)) return
        log.push(`${event.type} ${String(event.member)}`)
        listener(event.type, String(event.member))
      },
      async onAgentEvent(member, event) {
        if (!event.type.startsWith("agent-")) return
        await listener(event.type, member)
        log.push(`${event.type} ${member}`)
      },
    },
  })
  const wake = (target: string) => team.team.sendMessage({ from: "lead", target, message: "More.", delivery: "wakeup" })
  const started = async (call: string) => { await expect.poll(() => model.calls).toContain(call) }
  return { log, model, started, team, wake, peer: () => define("peer", "Peer.").createSession({ registry }) }
}

it("stops a run of the lead at the deadline of the team", async () => {
  const { log, team } = open({ waits: ["Lead.2"], operationTimeoutMs: 50 })
  await team.run("Go.")
  team.steer("More.")
  await team.whenQuiet()
  expect(log).toEqual(["member-run-start lead", "agent-start lead", "member-run-cancelled lead"])
  expect((await team.run("Again.")).text).toBe("Lead.3")
  await team.dispose()
})

it("keeps the answer of a run when a later run of the lead reaches the deadline", async () => {
  const { team } = open({ spawns: true, waits: ["Lead.3"], operationTimeoutMs: 50 })
  expect((await team.run("Go.")).text).toBe("Lead.2")
  await team.dispose()
})

it("ends a cancelled run of the lead before the cancellation returns", async () => {
  const { log, started, team } = open({ waits: ["Lead.2"] })
  await team.run("Go.")
  team.steer("More.")
  await started("Lead.2")
  await team.team.cancel("lead", new Error("Enough."))
  expect(log.at(-1)).toBe("member-run-cancelled lead")
  expect((await team.run("Again.")).text).toBe("Lead.3")
  await team.dispose()
})

it("does not tell the lead about a message run of a worker that was cancelled", async () => {
  const { log, model, started, team, wake } = open({ spawns: true, waits: ["Work.2"] })
  await team.run("Go.")
  const before = model.calls.length
  await wake("worker_1")
  await started("Work.2")
  await team.team.cancel("worker_1", new Error("Enough."))
  await team.whenQuiet()
  expect(log.at(-1)).toBe("member-run-cancelled worker_1")
  expect(model.calls.slice(before)).toEqual(["Work.2"])
  await team.dispose()
})

it("lets an input take over a message that the lead has not read", async () => {
  const { model, team } = open()
  await team.run("Go.")
  team.steer("More.")
  expect((await team.run("Again.")).text).toBe("Lead.2")
  await team.whenQuiet()
  expect(model.calls).toEqual(["Lead.1", "Lead.2"])
  await team.dispose()
})

it("reports the run of an attached session to the observers of the team", async () => {
  const { log, peer, team, wake } = open()
  team.team.attach(peer(), { name: "peer" })
  await wake("peer")
  await team.team.whenIdle("peer")
  expect(log).toEqual(["member-run-start peer", "agent-start peer", "member-run-end peer", "agent-end peer"])
  await team.dispose()
})

it("cancels an attached session at the deadline of the team", async () => {
  const { log, peer, team, wake } = open({ waits: ["Peer.1"], operationTimeoutMs: 50 })
  team.team.attach(peer(), { name: "peer" })
  await wake("peer")
  await team.team.whenIdle("peer")
  expect(log).toEqual(["member-run-start peer", "agent-start peer", "member-run-cancelled peer"])
  await team.dispose()
})

// A session of the application can leave out hasUnansweredInput, and can start its runs in its own way.
function custom(session: AgentSession, methods: Partial<AgentSession>): AgentSession {
  const own: Record<string, unknown> = { hasUnansweredInput: undefined, ...methods }
  return new Proxy(session, {
    get(target, key) {
      if (typeof key === "string" && key in own) return own[key]
      const value: unknown = Reflect.get(target, key, target)
      return typeof value === "function" ? value.bind(target) as unknown : value
    },
  })
}

it("does not start a run of the lead that a listener of the start cancels", async () => {
  const cancelled: Promise<void>[] = []
  const { log, model, team } = open({ waits: ["Lead.2"], listener(type) {
    if (type === "member-run-start") cancelled.push(team.team.cancel("lead", new Error("Enough.")))
  } })
  await team.run("Go.")
  team.steer("More.")
  await expect.poll(() => cancelled).toHaveLength(1)
  await cancelled[0]
  expect(log.at(-1)).toBe("member-run-cancelled lead")
  await team.whenQuiet()
  expect(model.calls).toEqual(["Lead.1"])
  await team.dispose()
})

it("sends the end of a run of the lead before the next run starts", async () => {
  const held = deferred()
  const { log, started, team } = open({ listener: type => type === "agent-end" ? held.promise : undefined })
  await team.run("Go.")
  team.steer("First.")
  await started("Lead.2")
  await team.team.whenIdle("lead", AbortSignal.timeout(50)).catch(() => undefined)
  team.steer("Second.")
  await new Promise(resolve => { setTimeout(resolve, 20) })
  expect(log.at(-1)).toBe("member-run-end lead")
  held.resolve()
  await started("Lead.3")
  await team.whenQuiet()
  expect(log).toEqual(Array.from({ length: 2 }, () =>
    ["member-run-start lead", "agent-start lead", "member-run-end lead", "agent-end lead"]).flat())
  await team.dispose()
})

it("answers two messages that wait for an attached session with one run", async () => {
  const { log, model, peer, team, wake } = open()
  const idle = deferred()
  team.team.attach(custom(peer(), { whenIdle: () => idle.promise }), { name: "peer" })
  await wake("peer")
  await wake("peer")
  idle.resolve()
  await team.team.whenIdle("peer")
  await expect.poll(() => log).toContain("agent-end peer")
  expect(model.calls).toEqual(["Peer.1"])
  await team.dispose()
})

it("drops the last event of an attached run that ends with an error", async () => {
  const { log, peer, team, wake } = open()
  const session = peer()
  let runs = 0
  team.team.attach(custom(session, { async runPending(options) {
    if (runs++ > 0) return { text: "", outcome: { reason: { kind: "completed" } } } as never
    await options?.onEvent?.({ type: "agent-end" } as never)
    throw new Error("Lost.")
  } }), { name: "peer" })
  await wake("peer")
  await team.team.whenIdle("peer")
  await wake("peer")
  await team.team.whenIdle("peer")
  expect(log).toEqual(["start", "error", "start", "end"].map(end => `member-run-${end} peer`))
  await team.dispose()
})
