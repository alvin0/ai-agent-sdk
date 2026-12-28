// When the lead hears about its workers, and what wakes it. Each text is what 0.1.19 gives.
import { setTimeout as sleep } from "node:timers/promises"
import { expect, it } from "vitest"
import { gate, openScript, told, type Script } from "./team-script-fixture.ts"

type Team = ReturnType<typeof openScript>["team"]
async function play(script: Script, options: object, act: (team: Team) => unknown) {
  const run = openScript(script, { modelToolSurface: "legacy", ...options })
  try { await act(run.team) } finally { await run.team.dispose() }
  return run
}
const of = (log: readonly string[], name: string) => log.filter(line => line.startsWith(name + " "))
const work = (name: string, more: object = {}) => ({ name, task: "work " + name, ...more })

it("ends the wait of a member when the host announces an instruction", async () => {
  const hold = gate()
  const { inputs } = await play({
    lead: [["spawn_agent", work("w")], ["wait_agents", { targets: ["w"] }]], w: [{ after: hold.passed }],
  }, { modelToolSurface: "lean" }, async team => {
    const run = team.run("go")
    await expect.poll(() => team.workers().length).toBe(1)
    await sleep(20)
    team.team.notifySteer("lead")
    await sleep(20)
    hold.open()
    await run
  })
  expect(inputs.filter(line => line.includes("timed_out"))).toMatchInlineSnapshot(`
    [
      "= {"results":[],"timed_out":false,"interrupted":true}",
    ]
  `)
})

it("starts the lead again after a reset and keeps its workers", async () => {
  const { log } = await play({}, {}, async team => {
    await team.lead.run("one")
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    await sleep(5)
    team.lead.reset()
    expect(team.lead.history.entries()).toHaveLength(0)
    await team.lead.run("two")
    expect(team.workers().map(worker => worker.name)).toEqual(["w"])
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: one",
      "lead 2: two",
    ]
  `)
})

it("names the cause of each run", async () => {
  const { events } = await play({}, {}, async team => {
    await team.run("go")
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    await team.team.followup("lead", "w", "more")
    await team.team.whenIdle("w")
    await sleep(5)
    await team.team.sendMessage({ from: "lead", target: "w", message: "note", delivery: "quiet" })
    team.team.wake("w", "host")
    await team.team.whenIdle("w")
    await sleep(5)
    team.steer("also")
    await sleep(20)
  })
  expect(told(events, "member-started")).toMatchInlineSnapshot(`
    [
      "member-started lead initial",
      "member-started w initial lead",
      "member-started w message lead",
      "member-started w host",
      "member-started lead steering",
    ]
  `)
})

it("starts nothing when the host wakes a worker without an input", async () => {
  const slots: string[] = []
  const { log } = await play({}, { maxWorkers: 1, team: { onEvent(event: { kind?: string; member?: string }) {
    if (event.kind === "slot-released") slots.push(event.member!)
  } } }, async team => {
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    await sleep(5)
    team.team.wake("w", "host")
    await sleep(10)
    expect(() => { team.team.wake("nobody", "host") }).toThrow("nobody")
    // The wake has taken the slot of the worker again.
    await expect(team.spawn(work("v"))).rejects.toThrow("2-member limit")
    expect(slots.filter(name => name === "w")).toHaveLength(1)
  })
  expect(of(log, "w")).toHaveLength(1)
})

it("tells a run of the team about a worker that the host starts meanwhile", async () => {
  const hold = gate()
  const { log } = await play({ lead: [{ after: hold.passed }], w: [{ after: () => sleep(20) }] }, {}, async team => {
    const run = team.run("go")
    await team.spawn(work("w"))
    hold.open()
    expect((await run).text).toBe("lead 2")
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: from w: | notice(w completed w 1)",
    ]
  `)
})

it("counts a worker as the lead's own when it starts right after the lead", async () => {
  const { log } = await play({ w: [{ after: () => sleep(20) }] }, {}, async team => {
    const run = team.lead.run("go")
    await team.spawn(work("w"))
    await run
    await team.whenQuiet()
    await sleep(20)
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: from w: | notice(w completed w 1)",
    ]
  `)
})

it("lets a caller that waits for the team follow a later run", async () => {
  const { log } = await play({ w: [{ after: () => sleep(20) }] }, {}, async team => {
    await team.spawn(work("w"))
    const quiet = team.whenQuiet()
    const run = team.run("go")
    await Promise.all([quiet, run])
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: from w: | notice(w completed w 1)",
    ]
  `)
})

it("gives a report that arrives during a failing run to one more run", async () => {
  const fail = gate()
  const { log } = await play({ lead: [undefined, { after: fail.passed, fail: "broke" }], w: [{ after: () => sleep(20) }],
    v: [{ after: () => sleep(20) }] }, {}, async team => {
    await team.spawn(work("w"))
    const run = team.run("go")
    await expect.poll(() => team.workers()[0]?.status).toBe("completed")
    await sleep(10)
    await team.spawn(work("v"))
    await expect.poll(() => team.workers()[1]?.status).toBe("completed")
    await sleep(10)
    fail.open()
    expect((await run).text).toBe("lead 3")
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: from w: | notice(w completed w 1)",
      "lead 3: from w: | notice(w completed w 1) | from v: | notice(v completed v 1)",
    ]
  `)
})

it("keeps the workers of the host when a run fails", async () => {
  const fail = gate()
  await play({ lead: [undefined, { after: fail.passed, fail: "broke" }],
    w: [{ after: () => sleep(20) }], v: [{ after: () => sleep(80) }] }, {}, async team => {
    await team.spawn(work("w"))
    const run = team.run("go").catch((error: unknown) => (error as Error).message)
    await expect.poll(() => team.workers()[0]?.status).toBe("completed")
    await sleep(10)
    await team.spawn(work("v"))
    fail.open()
    expect(await run).toContain("broke")
    expect(team.workers().map(worker => worker.name + " " + worker.status)).toEqual(["w completed", "v running"])
    expect((await team.awaitWorker("v"))?.succeeded).toBe(true)
  })
})

it("tells a running lead at once that the host has closed a worker", async () => {
  const hold = gate()
  const { log } = await play({ lead: [{ after: hold.passed, call: ["list_agents", {}] }], w: [{ after: () => sleep(500) }],
  }, {}, async team => {
    await team.spawn(work("w"))
    const run = team.lead.run("go")
    await sleep(10)
    await team.closeWorker("w")
    hold.open()
    await run
  })
  expect(of(log, "lead").map(line => line.replace(/= \[[^]*\] \|/, "= roster |"))).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: = roster | notice(w cancelled )",
    ]
  `)
})

it("reports a failed task of a worker that goes on with a message", async () => {
  const fail = gate()
  const { log, events } = await play({ w: [{ after: fail.passed, fail: "broke" }, { after: () => sleep(20) }] }, {},
    async team => {
      await team.spawn(work("w"))
      await sleep(5)
      await team.team.followup("lead", "w", "more")
      fail.open()
      await team.team.whenIdle("w")
      await sleep(20)
      await team.lead.run("go")
    })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: from w: | notice(w failed ) | from w: | notice(w completed w 2) | go",
    ]
  `)
  expect(told(events, "slot-released")).toEqual(["slot-released w"])
})

it("reports only the last of the runs for messages", async () => {
  const { log } = await play({ w: [undefined, { after: () => sleep(20), fail: "broke" }, { after: () => sleep(20) }] }, {},
    async team => {
      await team.spawn(work("w"))
      await team.awaitWorker("w")
      await sleep(5)
      await team.team.followup("lead", "w", "more")
      await sleep(5)
      await team.team.followup("lead", "w", "and more")
      await team.team.whenIdle("w")
      await sleep(20)
      await team.lead.run("go")
    })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: from w: | notice(w completed w 1) | from w: | notice(w completed w 3) | go",
    ]
  `)
})

it("keeps the notice about a worker whose result the lead has read", async () => {
  const { log, inputs } = await play({ lead: [["get_agent_result", { target: "w" }]] }, { autoLeadCoordination: false },
    async team => {
      const run = team.spawn(work("w"))
      await run
      await team.awaitWorker("w")
      await team.lead.run("go")
      await team.team.followup("lead", "w", "more")
      await team.team.whenIdle("w")
      await sleep(10)
      await team.lead.run("next")
    })
  expect(of(log, "lead").map(line => line.replace(/= \{[^]*\}/, "= result"))).toMatchInlineSnapshot(`
    [
      "lead 1: from w: | notice(w completed w 1) | go",
      "lead 2: = result",
      "lead 3: from w: | notice(w completed w 2) | next",
    ]
  `)
  expect(inputs.some(line => line.includes('"text": "w 1"') || line.includes("w 1"))).toBe(true)
})

it("lets a worker start from what the lead has heard until then", async () => {
  const hold = gate()
  const { log } = await play({ lead: [undefined, { after: hold.passed }] }, { defaultSpawnContext: "fork" }, async team => {
    await team.lead.run("one")
    const run = team.lead.run("two")
    await sleep(5)
    team.lead.inject("three")
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    hold.open()
    await run
  })
  expect(of(log, "w")).toMatchInlineSnapshot(`
    [
      "w 1: two | three | from lead: | work w",
    ]
  `)
})

it("does not run the lead again for an input that its run has read", async () => {
  const { log } = await play({ lead: [{ after: () => sleep(20) }] }, {}, async team => {
    const run = team.run("go")
    await sleep(5)
    team.lead.inject("also")
    await run
    await sleep(20)
  })
  expect(of(log, "lead")).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: also",
    ]
  `)
})

it("shows the lead as failed until a later run of the team has ended", async () => {
  const states: string[] = []
  const { log } = await play({ lead: [{ after: () => sleep(10), fail: "broke" }, { after: () => sleep(20) }],
    w: [{ after: () => sleep(40) }] }, {},
    async team => {
      const lead = () => { states.push(team.team.members()[0]!.status) }
      team.steer("go")
      lead()
      await team.spawn(work("w"))
      await sleep(20)
      lead()
      await team.awaitWorker("w")
      await sleep(10)
      lead()
      await sleep(40)
      lead()
    })
  expect(of(log, "lead").length).toBe(2)
  expect(states).toMatchInlineSnapshot(`
    [
      "running",
      "failed",
      "failed",
      "idle",
    ]
  `)
})

it("reports the answer to a message before the worker takes the next input", async () => {
  const { log } = await play({ lead: [{ after: () => sleep(15), call: ["send_input", { target: "w", message: "next" }] }],
    w: [undefined, { after: () => sleep(30) }, { after: () => sleep(30) }] }, { modelToolSurface: "lean" }, async team => {
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    await sleep(5)
    await team.team.followup("lead", "w", "more")
    await team.run("go")
  })
  expect(of(log, "lead").map(line => line.replace(/= \{.*?\}/, "= sent"))).toMatchInlineSnapshot(`
    [
      "lead 1: from w: | notice(w completed w 1) | go",
      "lead 2: = sent",
      "lead 3: from w: | notice(w completed w 2)",
      "lead 4: from w: | notice(w completed w 3)",
    ]
  `)
})
