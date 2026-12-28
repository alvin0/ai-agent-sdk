import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { createManagedAgentTeam, defineAgent, type AgentRunEvent, type AgentTeamEvent,
} from "../../../packages/core/src/agent/index.ts"

// What a host reads from a team, and what the model reads from the tools of a team.
type Step = readonly [tool: string, input: object] | "wait" | "fail" | undefined

class Model extends ModelAdapter {
  readonly calls: string[] = []
  readonly results: string[] = []
  readonly #steps: Readonly<Record<string, readonly Step[]>>

  constructor(steps: Readonly<Record<string, readonly Step[]>>) {
    super()
    this.#steps = steps
  }

  override async *stream({ messages, system = "", signal }: GenerateOptions): AsyncGenerator<StreamChunk> {
    const role = system.includes("Lead.") ? "lead" : "worker"
    const count = this.calls.filter(name => name === role).push("")
    this.calls.push(role)
    const last = messages.at(-1)?.content
    for (const block of typeof last === "object" ? last : []) {
      if (block.type !== "tool-result" || role !== "lead") continue
      this.results.push(block.content.map(part => part.type === "text" ? part.text : "").join(""))
    }
    const step = this.#steps[role]?.[count - 1]
    if (step === "fail") throw new Error("model down")
    if (step === "wait") await new Promise((_, reject) => {
      signal?.addEventListener("abort", () => { reject(signal.reason as Error) })
    })
    if (Array.isArray(step)) {
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId(`${role}-${count}`), name: step[0], arguments: JSON.stringify(step[1]),
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
      return
    }
    yield { type: "text-delta", index: 0, text: `${role} ${count}` }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

function open(steps: Readonly<Record<string, readonly Step[]>> = {}, options: object = {}) {
  const registry = new ModelRegistry()
  const model = new Model(steps)
  registry.registerAdapter(["offline"], model)
  const define = (id: string, instructions: string) => defineAgent({
    id, provider: "offline", model: "gpt-6-luna", mode: "basic", instructions, compaction: false,
  })
  const events: AgentTeamEvent[] = []
  const team = createManagedAgentTeam({
    registry, lead: define("lead", "Lead."), workerTemplate: define("worker", "Work."), delegationMode: "proactive",
    team: { onEvent: event => { events.push(event) } }, ...options,
  })
  const named = (...kinds: string[]) => events.flatMap(event => {
    const kind = event.type === "team-timeline" ? event.kind : event.type
    if (!kinds.includes(kind) || !("member" in event)) return []
    const status = "status" in event ? ` ${event.status}` : ""
    return [`${kind} ${typeof event.member === "string" ? event.member : event.member.name}${status}`]
  })
  return { define, events, model, named, registry, team }
}

const spawn = ["spawn_agent", { task: "Check.", name: "alpha" }] as const
const ended = ["member-settled", "slot-released", "worker-settled", "member-closed"]

it("publishes the lead as a member when the team starts, and a new worker as idle", async () => {
  const { events, named, team } = open()
  expect(events).toEqual([{ type: "member-attached", member: {
    name: "lead", agentId: "lead", kind: "local", conversationId: team.lead.conversationId, role: "lead",
    status: "idle", protocol: "in-process", deliveries: ["quiet", "wakeup"],
  } }])
  await team.spawn({ task: "Check.", name: "alpha" })
  expect(named("member-attached")).toEqual(["member-attached lead", "member-attached alpha"])
  expect(events.filter(event => event.type === "member-attached").map(event => event.member.status))
    .toEqual(["idle", "idle"])
  await team.dispose()
})

it("shows the fields of a member and of a worker in one order", async () => {
  const { team } = open({ lead: [spawn] })
  await team.run("Go.")
  expect(team.team.members().map(member => Object.keys(member).join())).toEqual(Array(2).fill(
    "name,agentId,kind,conversationId,role,status,protocol,deliveries,outcome",
  ))
  expect(Object.keys(team.workers()[0]!).join())
    .toBe("name,agentId,conversationId,task,status,context,dependsOn,writes,result")
  await team.dispose()
})

it("shows only the result of a run that the team started for the lead", async () => {
  const { team } = open({ lead: [undefined, spawn, undefined, "fail"] })
  await team.run("Go.")
  expect(team.team.members()[0]).not.toHaveProperty("outcome")
  await expect(team.run("Again.")).rejects.toThrow("Lead synthesis failed: model down")
  expect(team.team.members()[0]).toMatchObject({
    status: "failed", error: "model down", outcome: { kind: "failed", message: "model down" },
  })
  await team.dispose()
})

it("keeps the lead and the messages after the end of the team", async () => {
  const { team, named } = open({ lead: [spawn] })
  await team.run("Go.")
  const [lead] = team.team.members()
  const messages = team.team.messages()
  expect(messages.length).toBeGreaterThan(0)
  await team.dispose()
  expect(team.team.members()).toEqual([lead])
  expect(team.team.messages()).toEqual(messages)
  expect(team.workers()).toEqual([])
  expect(team.team.snapshot().members.map(member => member.attached)).toEqual([true, false])
  expect(named("member-closed")).toEqual(["member-closed alpha"])
})

it("publishes the end of an open worker before the disposal returns", async () => {
  const { model, named, team } = open({ worker: ["wait"] })
  await team.spawn({ task: "Check.", name: "alpha" })
  await expect.poll(() => model.calls).toEqual(["worker"])
  await team.dispose()
  expect(named(...ended)).toEqual([
    "member-settled alpha aborted", "slot-released alpha", "worker-settled alpha cancelled", "member-closed alpha",
  ])
})

it.each([
  ["the default reason", undefined, "managed agent team disposed"],
  ["the reason of the caller", new Error("Stop here"), "Stop here"],
])("rejects an open run of the lead with %s", async (_, reason, message) => {
  const { model, named, team } = open({ lead: ["wait"] })
  const run = team.run("Go.")
  const rejected = expect(run).rejects.toThrow(message)
  await expect.poll(() => model.calls).toEqual(["lead"])
  await (reason === undefined ? team.dispose() : team.dispose(reason))
  await rejected
  expect(named("lead-returned", "team-joined")).toEqual([])
})

it("keeps the result of a worker when somebody stops its next run", async () => {
  const { model, team } = open({ worker: [undefined, "wait"] })
  await team.spawn({ task: "Check.", name: "alpha" })
  await expect.poll(() => team.workers()[0]?.status).toBe("completed")
  await team.team.sendMessage({ from: "lead", target: "alpha", message: "More.", delivery: "wakeup" })
  await expect.poll(() => model.calls).toEqual(["worker", "worker"])
  await team.team.cancel("alpha")
  expect(team.workers()[0]).toMatchObject({ status: "completed", result: { text: "worker 1", succeeded: true } })
  expect(team.team.members()[1]).toMatchObject({ status: "idle", outcome: { kind: "completed", text: "worker 1" } })
  await team.dispose()
})

it("cancels only a run that a message started, not the task of a worker", async () => {
  const { model, team } = open({ worker: ["wait"] })
  await expect(team.team.cancel("alpha")).rejects.toThrow("unknown A2A member 'alpha'")
  await team.spawn({ task: "Check.", name: "alpha" })
  await expect.poll(() => model.calls).toEqual(["worker"])
  await team.team.cancel("alpha")
  expect(team.workers()[0]?.status).toBe("running")
  await team.dispose()
})

it("lets the observer of a worker add to the run that it watches", async () => {
  let sent = false
  const { model, named, team } = open({ worker: [["list_agents", {}]] }, {
    async onWorkerEvent(_worker: string, event: AgentRunEvent) {
      if (event.type !== "assistant-message" || sent) return
      sent = true
      await team.team.sendMessage({ from: "lead", target: "alpha", message: "More.", delivery: "wakeup" })
    },
  })
  await team.spawn({ task: "Check.", name: "alpha" })
  await team.whenQuiet()
  expect(model.calls.filter(role => role === "worker")).toHaveLength(2)
  expect(team.workers()[0]).toMatchObject({ status: "completed", result: { text: "worker 2" } })
  expect(named("member-run-start").filter(row => row.includes("alpha"))).toEqual([])
  await team.dispose()
})

it("does not start another run of the lead for a result that it has read", async () => {
  const { model, team } = open({ lead: [
    spawn, ["spawn_agent", { task: "Check.", name: "beta" }], ["wait_agents", {}],
  ] })
  expect((await team.run("Go.")).text).toBe("lead 4")
  expect(model.calls.filter(role => role === "lead")).toHaveLength(4)
  await team.dispose()
})

it("gives the model the results of the older tools as indented JSON", async () => {
  const { model, team } = open({ lead: [
    spawn, ["wait_agents", { targets: ["alpha"] }], ["list_agents", {}], ["get_agent_result", { target: "nobody" }],
    ["close_agent", { name: "alpha" }],
  ] }, { modelToolSurface: "legacy" })
  await team.run("Go.")
  const [spawned = "", waited = "", listed = "", unknown, closed] = model.results
  for (const text of [spawned, waited, listed]) expect(text).toBe(JSON.stringify(JSON.parse(text), null, 2))
  expect(Object.keys(JSON.parse(spawned) as object).slice(0, 5).join()).toBe("name,agentId,conversationId,task,status")
  expect(JSON.parse(waited)).toMatchObject({
    results: [{ worker: "alpha", status: "completed", text: "worker 1" }], settled: ["alpha"], timedOut: false,
  })
  expect(unknown).toContain("unknown A2A member 'nobody'")
  expect(closed).toBe('{\n  "worker": "alpha",\n  "closed": true,\n  "previousStatus": "completed"\n}')
  await team.dispose()
})
