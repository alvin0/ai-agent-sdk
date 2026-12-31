import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import {
  AgentTeam, createDefinedAgentTeam, type AgentTeamOptions, type AgentTeamEvent,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script, sleep } from "./upgrade-fixture"

function member(id: string) {
  return { agent: defineAgent({ id, instructions: "check", mode: "basic", model: "gpt-6-luna",
    provider: "offline", compaction: false }), description: "reader", sessionOptions: { conversationId: id + "-chat" } }
}

function group(options: AgentTeamOptions, model = new Script([])) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  return createDefinedAgentTeam({ team: new AgentTeam({ id: "desk", ...options }),
    registry, members: [member("lead"), member("worker")] })
}

async function rejected(action: () => unknown) {
  try {
    await action()
    return "accepted"
  } catch (e) {
    return (e as Error).message
  }
}

function send(team: AgentTeam, message: string) {
  return team.sendMessage({ from: "lead", target: "worker", message })
}

async function bounds() {
  const cases = [
    { maxMembers: 1 }, { maxMetadataBytes: 3 }, { maxMessages: 0 }, { maxMessageBytes: 16 },
    { maxMailboxBytes: 32 }, { maxMessages: 1 }, { minWaitTimeoutMs: 0 },
    { observerTimeoutMs: 0 }, { disposeTimeoutMs: 0 }, { operationTimeoutMs: 0 },
  ]
  const results = []
  for (const options of cases) {
    results.push(await rejected(async () => {
      const { team } = group(options)
      try {
        await send(team, "first")
        await send(team, "second")
      } finally {
        await team.dispose()
      }
    }))
  }
  return results
}

function eventName(event: AgentTeamEvent) {
  return event.type === "team-timeline" ? event.kind : event.type
}

const roster = (team: AgentTeam) => team.members().map(m => [m.name, m.role, m.status])

async function delivery() {
  const events: string[] = []
  const observed: string[] = []
  const agent: string[] = []
  const model = new Script([answer("awake"), answer("again")])
  const defined = group({ maxMessages: 1, mailboxOverflow: "evict-oldest", depth: 1, parentTeamId: "root",
    onEvent(e) { events.push(eventName(e)) }, onAgentEvent(member, e) { agent.push(member + "/" + e.type) },
  }, model)
  const { team } = defined
  const unsubscribe = team.subscribe(e => { observed.push(eventName(e)) })
  const quiet = await send(team, "first")
  await team.whenIdle("worker")
  const before = model.requests.length
  const receipt = await team.followup("lead", "worker", [{ type: "text", text: "second" }])
  await team.whenIdle("worker")
  unsubscribe()
  unsubscribe()
  const accepted = team.messages().map(m => [m.sender, m.target, m.delivery, m.content.at(-1)])
  const snapshot = team.snapshot()
  const active = roster(team)
  await send(team, "third")
  team.wake("worker")
  await team.whenIdle("worker")
  const unknown = await rejected(() => team.whenIdle("absent"))
  const self = await rejected(() => team.followup("lead", "lead", "self"))
  team.detach("worker")
  const detached = roster(team)
  const gone = await rejected(() => team.wake("worker"))
  await team.dispose()
  return { before, receipt: [quiet.delivery, receipt.delivery, receipt.target, receipt.status], accepted,
    requests: model.requests.map(r => r.messages.map(m => m.role)), active, detached, unknown, self, gone,
    ancestry: [snapshot.parentTeamId, snapshot.depth], events, observed, agent }
}

async function session() {
  const model = new Script([answer()])
  const defined = group({}, model)
  const port = defined.session("worker")
  const events = []
  for await (const e of port.stream("hello", { maxTokens: 17 })) events.push(e.type)
  const history = port.history.messages().map(m => m.role)
  const snapshot = port.snapshot()
  const compacted = await rejected(() => port.compact())
  port.reset()
  const reset = port.history.messages().length
  await defined.team.dispose()
  return { events, history, max: model.requests[0]?.maxTokens, id: snapshot.conversationId,
    agent: snapshot.agentId, compacted, reset }
}

async function link() {
  const { team } = group({})
  const calls: string[] = []
  const remove = team.linkAgent({ name: "peer", description: "remote", transport: {
    protocol: "example", agentId: "linked", async send(input) {
      calls.push(input.teamId, input.sender, input.senderAgentId)
      return { kind: "message", succeeded: true, text: "received", contextId: "ctx" }
    },
  } })
  const before = roster(team)
  const quiet = await rejected(() => team.sendMessage({ from: "lead", target: "peer", message: "no" }))
  const receipt = await team.followup("worker", "peer", "remote")
  await team.whenIdle("peer")
  remove()
  remove()
  const after = roster(team)
  await team.dispose()
  return { before, after, calls, result: receipt.result, quiet }
}

function ready() {
  let enter = () => {}
  const promise = new Promise<void>(resolve => { enter = resolve })
  return { promise, enter }
}

class Held extends Script {
  readonly started = ready()
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.started.enter()
    const signal = request.signal
    if (signal) {
      signal.throwIfAborted()
      await new Promise<void>(r => signal.addEventListener("abort", () => r(), { once: true }))
      signal.throwIfAborted()
    }
    yield* answer()
  }
}

async function blocked(manual: boolean) {
  const events: string[] = []
  const model = new Held([])
  const { team } = group({ operationTimeoutMs: manual ? 5000 : 100,
    onEvent(e) { if (e.type !== "team-timeline") events.push(e.type) } }, model)
  try {
    await team.followup("lead", "worker", "start")
    await model.started.promise
    const busy = await rejected(() => team.detach("worker"))
    if (manual) await team.cancel("worker")
    await team.whenIdle("worker")
    return { busy, status: roster(team), events }
  } finally {
    await team.dispose()
  }
}

async function observing() {
  const hold = ready()
  const entered = ready()
  const { team } = group({ disposeTimeoutMs: 80, observerTimeoutMs: 5000, onAgentEvent(_, event) {
    if (event.type === "agent-end") {
      entered.enter()
      return hold.promise
    }
    return undefined
  } }, new Script([answer()]))
  try {
    await team.followup("lead", "worker", "go")
    await entered.promise
    let done = false
    const idle = team.whenIdle("worker").then(() => { done = true })
    await new Promise(resolve => setTimeout(resolve, 0))
    const before = [done, team.members().find(m => m.name === "worker")?.status]
    const busy = await rejected(() => team.detach("worker"))
    const cancellation = await rejected(() => team.cancel("worker").catch((e: unknown) => {
      throw Error((e as { code: string }).code + " " + (e as Error).message)
    }))
    hold.enter()
    await idle
    return { before, done, busy, cancellation }
  } finally {
    hold.enter()
    await team.dispose()
  }
}

class Paused extends Script {
  readonly started = ready()
  readonly resume = ready()
  constructor(private readonly pauseAt: number, readonly chunks: StreamChunk[][] = []) { super([]) }
  override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
    const chunks = this.chunks[this.requests.length] ?? answer()
    this.requests.push(request)
    if (this.requests.length === this.pauseAt + 1) {
      request.signal?.addEventListener("abort", this.resume.enter, { once: true })
      this.started.enter()
      await this.resume.promise
    }
    yield* chunks
  }
}

function logged(events: string[], operationTimeoutMs: number): AgentTeamOptions {
  return { operationTimeoutMs, onEvent(e) {
    if (e.type.startsWith("member-run-")) events.push(e.type)
  } }
}

async function queued(manual: boolean) {
  const events: string[] = []
  const model = new Paused(0)
  const defined = group(logged(events, manual ? 5000 : 100), model)
  const { team } = defined
  const direct = defined.session("worker").run("direct")
  try {
    await model.started.promise
    await team.followup("lead", "worker", "queued")
    await sleep(0)
    if (manual) await team.cancel("worker")
    else await sleep(260)
    const before = { events: [...events], roster: roster(team) }
    model.resume.enter()
    await direct
    await team.whenIdle("worker")
    return { before, events, roster: roster(team) }
  } finally {
    model.resume.enter()
    await team.dispose()
  }
}

async function repeated() {
  const events: string[] = []
  const hold = ready()
  const entered = ready()
  const model = new Paused(1)
  const { team } = group({ ...logged(events, 400), onAgentEvent(_, event) {
    if (event.type === "agent-end") {
      entered.enter()
      return hold.promise
    }
    return undefined
  } }, model)
  try {
    await team.followup("lead", "worker", "one")
    await entered.promise
    await team.followup("lead", "worker", "two")
    await sleep(260)
    hold.enter()
    await model.started.promise
    await sleep(250)
    model.resume.enter()
    await team.whenIdle("worker")
    return { events, roster: roster(team) }
  } finally {
    hold.enter()
    model.resume.enter()
    await team.dispose()
  }
}

function timing(key: string, value: unknown) {
  return key === "waitedMs" ? typeof value === "number" && value >= 0 : value
}

async function retained() {
  const model = new Paused(1, [answer("first"), answer("second"),
    batch(call("w", "wait_agents", '{"targets":["worker"]}')),
    batch(call("p", "get_agent_result", '{"target":"worker"}'))])
  const defined = group({}, model)
  const { team } = defined
  try {
    await team.followup("lead", "worker", "one")
    await team.whenIdle("worker")
    await team.followup("lead", "worker", "two")
    await model.started.promise
    await team.cancel("worker")
    model.resume.enter()
    const tools: unknown[] = []
    await defined.session("lead").run("report", { onEvent(e) {
      if (e.type !== "tool-result") return
      for (const b of e.result.content) if (b.type === "text") tools.push(JSON.parse(b.text, timing))
    } })
    return { tools, roster: roster(team) }
  } finally {
    model.resume.enter()
    await team.dispose()
  }
}

async function sample() {
  return { bounds: await bounds(), delivery: await delivery(), session: await session(), link: await link(),
    queued: await queued(true), expired: await queued(false), repeated: await repeated(), retained: await retained(),
    observing: await observing(), cancel: await blocked(true), deadline: await blocked(false) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("controls named sessions, observes wakes and links a transport without a managed lead", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_operations.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
