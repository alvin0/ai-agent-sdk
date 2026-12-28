// Workers that a factory of the application makes. Each text is what 0.1.19 gives.
import { setTimeout as sleep } from "node:timers/promises"
import { expect, it } from "vitest"
import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, told, type Script } from "./team-script-fixture.ts"

type Team = ReturnType<typeof openScript>["team"]
interface Request { readonly name: string }
const work = (name: string, more: object = {}) => ({ name, task: "work " + name, ...more })
const made = () => defineAgent({ id: "worker", provider: "offline", model: "gpt-6-luna", mode: "basic",
  instructions: "Work.", compaction: false })

async function play(script: Script, make: (request: Request) => unknown, act: (team: Team) => unknown,
  options: object = {}) {
  const run = openScript(script, { modelToolSurface: "lean", workerFactory: make, workerTemplate: undefined, ...options })
  try { await act(run.team) } finally { await run.team.dispose() }
  return run
}

it.each(["lean", "legacy"])("makes the workers of one reply side by side (%s)", async surface => {
  const order: string[] = []
  const hold = gate()
  await play({ lead: [{ calls: ["a", "b", "c"].map(name => ["spawn_agent", work(name)]) }] }, async ({ name }) => {
    order.push("make " + name)
    if (name === "c") hold.open()
    await hold.passed()
    order.push("made " + name)
    return made()
  }, team => team.run("go"), { modelToolSurface: surface })
  expect(order).toEqual(["make a", "make b", "make c", "made a", "made b", "made c"])
})

it("does not wake the lead for a worker whose factory ends after the run of the lead", async () => {
  const hold = gate()
  const { log, events } = await play({ lead: [{ after: () => sleep(20) }] }, async () => {
    await hold.passed()
    return made()
  }, async team => {
    const lead = team.lead.run("first")
    const spawned = team.spawn(work("w"))
    await lead
    hold.open()
    await spawned
    await team.awaitWorker("w")
    await sleep(10)
    await team.run("second")
  })
  expect(told(events, "lead-woken", "member-started")).toMatchInlineSnapshot(`
    [
      "member-started lead initial",
      "member-started w initial lead",
      "member-started lead follow-up w",
    ]
  `)
  expect(log).toMatchInlineSnapshot(`
    [
      "lead 1: first",
      "w 1: from lead: | work w",
      "lead 2: from w: | notice(w completed w 1) | second",
    ]
  `)
})

it("tells apart the workers that work and the ones that are being made", async () => {
  const hold = gate()
  const { events } = await play({ lead: [["spawn_agent", work("w")], { after: () => sleep(15) }],
    w: [{ after: () => sleep(30) }] }, async ({ name }) => {
    if (name === "late") await hold.passed()
    return made()
  }, async team => {
    const run = team.run("go")
    await sleep(10)
    expect(team.workers().length).toBe(1)
    const late = team.spawn(work("late"))
    await sleep(40)
    hold.open()
    await late
    await run
  })
  expect(events.flatMap(event => event.type === "team-timeline"
    && (event.kind === "lead-returned" || event.kind === "team-joined")
    ? [[event.kind, event.busy, event.preparing].join(" ")] : [])).toMatchInlineSnapshot(`
      [
        "lead-returned 1 1",
        "team-joined 0 0",
      ]
    `)
})

it("lists the workers in the order in which they were made", async () => {
  const slow = gate()
  const { inputs } = await play({ lead: [["list_agents", {}]] }, async ({ name }) => {
    if (name === "slow") await slow.passed()
    return made()
  }, async team => {
    const first = team.spawn(work("slow"))
    await team.spawn(work("fast"))
    slow.open()
    await first
    expect(team.workers().map(worker => worker.name)).toEqual(["fast", "slow"])
    expect(team.team.members().map(member => member.name)).toEqual(["lead", "fast", "slow"])
    await team.lead.run("go")
  }, { modelToolSurface: "legacy" })
  expect(inputs.flatMap(line => [...line.matchAll(/"name": ?"(\w+)"/g)].map(([, name]) => name)))
    .toEqual(["lead", "fast", "slow"])
})

it("goes on when a factory fails", async () => {
  const { log, events } = await play({ lead: [{ calls: [["spawn_agent", work("w")], ["spawn_agent", work("v")]] }], v: [{ after: () => sleep(20) }] },
    async ({ name }) => {
      await sleep(5)
      if (name === "w") throw new Error("no " + name)
      return made()
    }, team => team.run("go"))
  expect(log).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "v 1: from lead: | work v",
      "lead 2: = [TOOL_FAILED] no w | = {"target":"v","status":"running"}",
      "lead 3: from v: | notice(v completed v 1)",
    ]
  `)
  expect(told(events, "spawn-rejected", "spawn-accepted", "slot-released")).toMatchInlineSnapshot(`
    [
      "spawn-rejected w TEAM_SPAWN_SETUP_FAILED busy=0",
      "slot-released w",
      "spawn-accepted v",
      "slot-released v",
    ]
  `)
})

it("does not run the lead again for a message that it has answered", async () => {
  const { log } = await play({ lead: [{ after: () => sleep(30) }], w: [["send_message", { target: "lead", message: "note" }]] },
    made, async team => {
      const run = team.lead.run("go")
      await team.spawn(work("w"))
      await run
      await team.awaitWorker("w")
      await sleep(10)
      await team.team.sendMessage({ from: "w", target: "lead", message: "later", delivery: "quiet" })
      await team.whenQuiet()
    }, { modelToolSurface: "legacy", collaboration: true })
  expect(log.filter(line => line.startsWith("lead"))).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: from w: | note | All collaboration members are idle. Read task_list for shared findings and any unfinished tasks, then synthesize the answer or explicitly resume needed work. | from w: | notice(w completed w 2)",
    ]
  `)
})
