import { expect, it } from "vitest"
import { AgentTeam, type SendAgentMessageRequest } from "../../../packages/core/src/agent/index.ts"
import { openScript, type Script, type Turn } from "./team-script-fixture.ts"

// An application can give a managed team its own `AgentTeam`. Tasks, reports, follow-ups and messages of
// the members then go through its `sendMessage`, and a cancellation goes through its `cancel`. These rules
// come from the TypeScript implementation, and this file passes on its sources too.
type Send = (request: SendAgentMessageRequest, next: () => Promise<unknown>) => Promise<unknown>
const task = (name: string, more = {}) => ["spawn_agent", { name, task: `Do ${name}.`, ...more }] as const
const more = (target: string) => ["send_input", { target, message: "More." }] as const
const slow = (ms: number): Turn => ({ after: () => new Promise(resolve => setTimeout(resolve, ms)) })
const never = () => new Promise<never>(() => {})
const kind = (message: unknown) => String(message).startsWith("Managed worker settlement") ? "report" : String(message)

function open(script: Script, { send = (_, next) => next(), cancel }: {
  send?: Send; cancel?: (name: string, next: () => Promise<unknown>) => Promise<unknown>
}, options: object = {}) {
  const sent: string[] = []
  const cancelled: string[] = []
  class Shared extends AgentTeam {
    override sendMessage(request: SendAgentMessageRequest) {
      sent.push(`${request.from} > ${request.target}: ${kind(request.message)}`)
      return send(request, () => super.sendMessage(request)) as ReturnType<AgentTeam["sendMessage"]>
    }

    override cancel(name: string, reason?: unknown) {
      cancelled.push(name)
      const next = () => super.cancel(name, reason)
      return (cancel === undefined ? next() : cancel(name, next)) as ReturnType<AgentTeam["cancel"]>
    }
  }
  const opened = openScript(script, { team: new Shared(), ...options })
  const requests = (name: string) => opened.log.filter(line => line.startsWith(`${name} `))
    .map(line => line.slice(line.indexOf(": ") + 2))
  return { ...opened, sent, cancelled, requests }
}

it("sends tasks, follow-ups and reports", async () => {
  const { team, sent, requests } = open({
    lead: [task("alpha"), task("beta", { dependsOn: ["alpha"] }), undefined, more("alpha")] }, {})
  expect((await team.run("Go.")).text).toMatch(/^lead \d$/)
  expect(sent).toContain("lead > alpha: Do alpha.")
  expect(sent).toContain("lead > beta: Do beta.")
  expect(sent).toContain("alpha > lead: report")
  expect(requests("alpha")[0]).toBe("from lead: | Do alpha.")
  await team.dispose()
})

it.each(["before the first run", "between runs"])("uses a sender installed %s", async timing => {
  const spawn = task("alpha")
  const { team } = openScript({ lead: timing === "between runs" ? [undefined, spawn] : [spawn] })
  const sent: string[] = []
  try {
    if (timing === "between runs") await team.run("First.")
    const send = team.team.sendMessage.bind(team.team)
    team.team.sendMessage = request => {
      sent.push(`${request.from} > ${request.target}: ${kind(request.message)}`)
      return send(request)
    }
    await team.run("Go.")
    expect(sent).toEqual(["lead > alpha: Do alpha.", "alpha > lead: report"])
  } finally {
    await team.dispose()
  }
})

it("still tells the lead when the sender refuses a report", async () => {
  const { team, requests } = open({ lead: [task("alpha")] },
    { send: (request, next) => request.target === "lead" ? Promise.reject(new Error("no mail")) : next() })
  await team.run("Go.")
  expect(requests("lead").at(-1)).toBe("notice(alpha completed alpha 1)")
  await team.dispose()
})

it("fails a worker whose task the sender refuses", async () => {
  const { team, requests } = open({ lead: [task("alpha")] },
    { send: (request, next) => request.target === "alpha" ? Promise.reject(new Error("no mail")) : next() })
  await team.run("Go.")
  expect(requests("alpha")).toEqual([])
  expect(team.workers().filter(worker => worker.status === "completed")).toEqual([])
  await expect(team.spawn({ name: "beta", task: "Do beta." })).resolves.toBeDefined()
  await team.dispose()
})

it("ends a spawn that waits for its sender with the call, the time limit or the team", async () => {
  const { team } = open({}, { send: never }, { spawnTimeoutMs: 60 })
  await expect(team.spawn({ name: "alpha", task: "Do alpha." }, AbortSignal.timeout(10))).rejects.toThrow()
  await expect(team.spawn({ name: "beta", task: "Do beta." })).rejects.toThrow()
  const waiting = expect(team.spawn({ name: "gamma", task: "Do gamma." })).rejects.toThrow()
  await team.dispose()
  await waiting
})

it("gives a running lead the report that the sender passes on", async () => {
  const { team, sent, requests } = open({ lead: [task("alpha"), { ...slow(60), call: ["list_agents", {}] }] },
    { send: async (_, next) => { await slow(10).after?.(); return next() } })
  await team.run("Go.")
  expect(sent).toEqual(["lead > alpha: Do alpha.", "alpha > lead: report"])
  expect(requests("lead")).toHaveLength(3)
  expect(requests("lead")[2]).toContain("from alpha: | notice(alpha completed alpha 1)")
  await team.dispose()
})

it.each<[string, () => Promise<unknown>]>([
  ["rejects", () => Promise.reject(new Error("no cancel"))],
  ["never answers", never],
])("closes a worker when the own cancellation %s", async (_, answer) => {
  const { team, cancelled } = open({ alpha: [slow(5000)] }, { cancel: answer }, { closeTimeoutMs: 60 })
  await team.spawn({ name: "alpha", task: "Do alpha." })
  await team.closeWorker("alpha").catch(() => undefined)
  expect(cancelled).toContain("alpha")
  expect(team.workers()).toEqual([])
  await team.dispose().catch(() => undefined)
})
