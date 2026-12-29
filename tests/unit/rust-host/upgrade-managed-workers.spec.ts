import { expect, it } from "vitest"
import { defineAgent, defineTool } from "@alvin0/ai-agent-sdk-core/agent"
import { gate, openScript, told } from "./team-script-fixture.ts"

const task = (name: string) => ({ name, task: "Read " + name, context: "fresh" as const })

it("retains spawn order when workers settle in reverse and routes busy mail before the next answer", async () => {
  const a = gate(), b = gate(), first = gate(), second = gate()
  const { team, log, events } = openScript({
    alpha: [{ after() { first.open(); return a.passed() } }], beta: [{ after() { second.open(); return b.passed() } }],
  }, { maxWorkers: 2 })
  try {
    await Promise.all([team.spawn(task("alpha")), team.spawn(task("beta"))])
    await Promise.all([first.passed(), second.passed()])
    await expect(team.spawn(task("gamma"))).rejects.toThrow("managed agent team reached its 2-worker limit")
    await team.team.sendMessage({ from: "lead", target: "alpha", message: "new evidence", delivery: "wakeup" })
    b.open()
    await team.awaitWorker("beta")
    a.open()
    await team.awaitWorker("alpha")
    await team.team.whenIdle("alpha")
    expect({ log, order: team.workers().map(w => [w.name, w.status, w.result?.text]),
      events: told(events, "member-started", "spawn-rejected", "member-finished") }).toMatchInlineSnapshot(`
        {
          "events": [
            "member-started alpha initial lead",
            "member-started beta initial lead",
            "spawn-rejected gamma TEAM_WORKER_LIMIT busy=2",
            "member-started alpha message lead",
          ],
          "log": [
            "alpha 1: from lead: | Read alpha",
            "beta 1: from lead: | Read beta",
            "alpha 2: from lead: | new evidence",
          ],
          "order": [
            [
              "alpha",
              "completed",
              "alpha 2",
            ],
            [
              "beta",
              "completed",
              "beta 1",
            ],
          ],
        }
      `)
  } finally {
    a.open()
    b.open()
    await team.dispose()
  }
})

it("closes a worker during a streamed response and ends its lifecycle only once", async () => {
  const entered = gate(), suspended = gate(), order: string[] = []
  const { team, events } = openScript({ w: [{ after() { entered.open(); return suspended.passed() } }] }, {
    workerSessionOptions: { lifecycleHooks: { SessionEnd: [{ handler() { order.push("end") } }] } },
  })
  try {
    await team.spawn(task("w"))
    await entered.passed()
    const done = team.awaitWorker("w").then(r => r?.text, (e: Error) => e.message)
    await team.closeWorker("w")
    await expect(team.closeWorker("w")).rejects.toThrow("unknown managed worker 'w'")
    expect({ order, done: await done, workers: team.workers().map(w => [w.name, w.status]),
      events: told(events, "member-started", "member-finished") }).toMatchInlineSnapshot(`
        {
          "done": undefined,
          "events": [
            "member-started w initial lead",
          ],
          "order": [
            "end",
          ],
          "workers": [],
        }
      `)
  } finally {
    suspended.open()
    await team.dispose()
  }
})

it("aborts the lead while the lead's worker is producing its answer", async () => {
  const entered = gate(), paused = gate(), controller = new AbortController()
  const { team, events } = openScript({
    lead: [["spawn_agent", task("w")], ["wait_agents", { targets: ["w"] }]],
    w: [{ after() { entered.open(); return paused.passed() } }],
  }, { modelToolSurface: "lean" })
  try {
    const done = team.run("ask w", { signal: controller.signal }).then(r => r.text,
      (e: Error & { code?: string }) => [e.code, e.message])
    await entered.passed()
    controller.abort(new Error("no more work"))
    expect({ done: await done, workers: team.workers().map(w => [w.name, w.status]),
      events: told(events, "member-started", "member-finished") }).toMatchInlineSnapshot(`
        {
          "done": [
            "AGENT_RUN_FAILED",
            "no more work",
          ],
          "events": [
            "member-started lead initial",
            "member-started w initial lead",
          ],
          "workers": [],
        }
      `)
  } finally {
    paused.open()
    await team.dispose()
  }
})

it.each(["allow", "deny"])("retains worker hook and approval order for %s", async decision => {
  const order: string[] = []
  const inspect = defineTool({
    name: "inspect", description: "Look at a file", parameters: { type: "object" },
    execute() { order.push("execute"); return "checked" },
  })
  const workerTemplate = defineAgent({ id: "review", model: "gpt-6-luna", provider: "offline",
    instructions: "Review.", tools: [inspect] })
  const { team, log } = openScript({ w: [["inspect", {}]] }, { workerTemplate, workerSessionOptions: {
    hooks: {
      async beforeStep() { order.push("beforeStep"); return { kind: "proceed" } },
      async afterToolBatch() { order.push("afterToolBatch") },
    },
    interceptors: [{ name: "review", async before(ctx: { toolName: string }) {
      order.push("before " + ctx.toolName)
      return { kind: "ask", reason: "confirm" }
    } }],
    approvals: { async request(req: { reason: string }) { order.push("request " + req.reason); return decision } },
  } })
  try {
    await team.spawn(task("w"))
    const worker = await team.awaitWorker("w")
    const allowed = decision === "allow"
    expect(worker?.text).toBe("w 2")
    expect(order).toEqual(["beforeStep", "before inspect", "request confirm", ...allowed ? ["execute"] : [],
      "afterToolBatch", "beforeStep"])
    expect(log).toEqual(["w 1: from lead: | Read w", "w 2: = " + (allowed ? "checked" : "[TOOL_DENIED] confirm")])
  } finally { await team.dispose() }
})
