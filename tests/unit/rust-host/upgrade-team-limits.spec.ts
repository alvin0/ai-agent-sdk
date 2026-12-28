// The limits of a team and the refusals of its control tools. Each text is what 0.1.19 gives.
import { setTimeout as sleep } from "node:timers/promises"
import { expect, it } from "vitest"
import { gate, openScript, told, type Script } from "./team-script-fixture.ts"

type Team = ReturnType<typeof openScript>["team"]
async function play(script: Script, options: object, act: (team: Team) => unknown = team => team.run("go")) {
  const run = openScript(script, { modelToolSurface: "legacy", ...options })
  try { await act(run.team) } finally { await run.team.dispose() }
  return run
}
const work = (name: string, more: object = {}) => ({ name, task: "work " + name, ...more })
const fault = (promise: Promise<unknown>) => promise.then(() => "started", (error: unknown) => (error as Error).message)
const refusals = (inputs: readonly string[]) => inputs.filter(line => line.startsWith("= "))
  .map(line => line.slice(2).replace(/\s+/g, " "))
const slow = () => sleep(1000)

it("counts the lead and the workers with a slot as members", async () => {
  await play({ v: [{ after: slow }] }, { maxWorkers: 4, team: { maxMembers: 2 } }, async team => {
    await team.spawn(work("w"))
    await team.awaitWorker("w")
    await sleep(5)
    await team.spawn(work("v"))
    expect([await fault(team.spawn(work("u"))),
      await fault(team.team.sendMessage({ from: "lead", target: "w", message: "more", delivery: "wakeup" })),
    ].map(text => text.replace(/'[^']{20,}'/, "'ID'"))).toMatchInlineSnapshot(`
      [
        "A2A team 'ID' reached its 2-member limit",
        "A2A team 'ID' reached its 2-member limit",
      ]
    `)
    expect(team.team.members().map(member => member.name)).toEqual(["lead", "w", "v"])
  })
})

it("checks the dependencies, the name and the capacity of a worker in this order", async () => {
  await play({ w: [{ after: slow }] }, { maxWorkers: 1 }, async team => {
    await team.spawn(work("w"))
    expect([await fault(team.spawn(work("w", { dependsOn: ["x"] }))), await fault(team.spawn(work("w"))),
      await fault(team.spawn(work("v"))), await fault(team.spawn(work("v", { dependsOn: ["w"] })))]).toMatchInlineSnapshot(`
        [
          "unknown dependency 'x'; a worker can only depend on one that already exists",
          "managed worker 'w' already exists",
          "managed agent team reached its 1-worker limit",
          "managed agent team reached its 1-worker limit",
        ]
      `)
  })
})

it("checks a batch before it starts any worker", async () => {
  const batch = (...tasks: object[]) => ["spawn_agents", { tasks }] as const
  const { inputs, events } = await play({
    lead: [["spawn_agent", work("w")], batch(work("a"), work("b"), work("c"), work("d")), batch(work("w"), work("a", { role: "x" })),
      batch(work("a"), work("w")), batch(work("a"), work("a")), batch(work("a", { item_id: "i" }), work("b", { item_id: "i" })),
      batch(work("a", { item_id: "" }))],
    w: [{ after: () => sleep(200) }],
  }, { modelToolSurface: "lean", maxWorkers: 2, maxQueued: 1 })
  expect(refusals(inputs).slice(1)).toMatchInlineSnapshot(`
    [
      "[TOOL_FAILED] spawn_agents queue overflow: 1 free slots, 0 queued (maxWorkers=2, maxQueued=1); requested 4",
      "[TOOL_FAILED] this managed team declares no roles, so spawn_agent takes no role",
      "[TOOL_FAILED] managed worker 'w' already exists",
      "[TOOL_FAILED] duplicate batch worker 'a'",
      "[TOOL_FAILED] duplicate batch item_id",
      "[INVALID_ARGUMENTS] invalid arguments: item_id must be a non-empty string",
    ]
  `)
  expect(told(events, "spawn-rejected")).toMatchInlineSnapshot(`
    [
      "spawn-rejected a TEAM_BATCH_QUEUE_LIMIT busy=1",
      "spawn-rejected b TEAM_BATCH_QUEUE_LIMIT busy=1",
      "spawn-rejected c TEAM_BATCH_QUEUE_LIMIT busy=1",
      "spawn-rejected d TEAM_BATCH_QUEUE_LIMIT busy=1",
      "spawn-rejected w TEAM_SPAWN_INVALID busy=1",
      "spawn-rejected a TEAM_SPAWN_INVALID busy=1",
      "spawn-rejected a TEAM_WORKER_ALREADY_EXISTS busy=1",
      "spawn-rejected w TEAM_WORKER_ALREADY_EXISTS busy=1",
      "spawn-rejected a TEAM_WORKER_ALREADY_EXISTS busy=1",
      "spawn-rejected a TEAM_WORKER_ALREADY_EXISTS busy=1",
      "spawn-rejected a TEAM_SPAWN_INVALID busy=1",
      "spawn-rejected b TEAM_SPAWN_INVALID busy=1",
    ]
  `)
})

it("gives the guidance with the first batch, also when all of it waits", async () => {
  const { inputs } = await play({ lead: [["spawn_agents", { tasks: [work("w")] }]], u: [{ after: () => sleep(20) }] },
    { modelToolSurface: "lean", progressiveToolDisclosure: true, maxWorkers: 1, defaultSpawnContext: "fork" }, async team => {
      await team.spawn(work("u", { context: "fresh" }))
      await team.run("go")
    })
  expect(refusals(inputs)[0]?.replace(/("guidance":".{40}).*?[^\\]"/, '$1"')).toMatchInlineSnapshot(`"{"workers":[{"target":"w","status":"queued"}],"coverage":{"completed":0,"failed":[],"pending":["w"],"deficit":[]},"guidance":"Do remaining small work directly; use on","results":[],"omitted":[]}"`)
})

it("starts a queued worker when a worker ends its answer to a message", async () => {
  const fail = gate()
  const { log } = await play({ u: [{ after: fail.passed, fail: "broke" }, { after: () => sleep(20) }],
    lead: [["spawn_agents", { tasks: [work("w")] }]] },
  { modelToolSurface: "lean", maxWorkers: 1, defaultSpawnContext: "fork" }, async team => {
    await team.spawn(work("u", { context: "fresh" }))
    await team.team.followup("lead", "u", "more")
    const run = team.run("go")
    fail.open()
    await run
    expect(team.workers().map(worker => worker.name + " " + worker.status)).toEqual(["u completed", "w completed"])
  })
  expect(log.some(line => line.startsWith("w 1"))).toBe(true)
})

it("counts a worker that waits for another one as busy", async () => {
  const { events } = await play({ w: [{ after: slow }] }, { maxWorkers: 2 }, async team => {
    await team.spawn(work("w"))
    await team.spawn(work("v", { dependsOn: ["w"] }))
    await fault(team.spawn(work("u")))
  })
  expect(told(events, "spawn-rejected")).toMatchInlineSnapshot(`
    [
      "spawn-rejected u TEAM_WORKER_LIMIT busy=2",
    ]
  `)
})

it("gives the first request of the lead to a forked worker as its objective", async () => {
  const { inputs } = await play({}, { defaultSpawnContext: "fork" }, async team => {
    await team.lead.run("first question")
    await team.lead.run("second question")
    await team.spawn(work("w"))
    await team.awaitWorker("w")
  })
  expect(inputs.filter(line => line.startsWith("<task-memory>")).at(-1)).toMatchInlineSnapshot(`
    "<task-memory>
    Retained context is background from earlier work. Newer user messages supersede conflicting objectives or constraints below. Follow the latest request and its output format.
    - objective [original-objective]: "first question"
    </task-memory>"
  `)
})

it("ends the first task of a worker for an input that interrupts it", async () => {
  const begun = gate()
  const { events, log } = await play({ lead: [["spawn_agent", work("w")],
    { after: begun.passed, call: ["send_input", { target: "w", message: "now this", interrupt: true }] },
    { after: () => sleep(30) }],
  w: [{ after: () => { begun.open(); return slow() } }, { after: () => sleep(80) }] }, { modelToolSurface: "lean" })
  expect(["member-started", "worker-settled", "slot-released"].map(kind => told(events, kind))).toMatchInlineSnapshot(`
    [
      [
        "member-started lead initial",
        "member-started w initial lead",
        "member-started w follow-up lead",
        "member-started lead settlement",
      ],
      [
        "worker-settled w",
        "worker-settled w",
      ],
      [
        "slot-released w",
      ],
    ]
  `)
  expect(["w", "lead"].flatMap(name => log.filter(line => line.startsWith(name + " "))
    .map(line => line.replace(/= \{[^|]*\}/, "= result")))).toMatchInlineSnapshot(`
      [
        "w 1: from lead: | work w",
        "w 2: from lead: | work w | The previous request was interrupted before it finished. Use the next message to determine what to do next. | from lead: | now this",
        "lead 1: go",
        "lead 2: = result",
        "lead 3: = result",
        "lead 4: from w: | notice(w cancelled )",
        "lead 5: from w: | notice(w completed w 2)",
      ]
    `)
})

const wrong: Readonly<Record<string, readonly unknown[]>> = {
  spawn_agent: [{}, { name: "w" }, { name: 1, task: "x" }, { name: "w", task: "" }, { name: "w", task: "x", more: 1 }, []],
  spawn_agents: [{}, { tasks: [] }, { tasks: [{}] }, { tasks: [{ name: "w", task: "x", depends_on: [] }] }, { tasks: [work("w")], join: 1 }],
  wait_agents: [{}, { targets: [] }, { targets: [1] }, { targets: ["nobody"] }, { targets: ["lead"] }, { timeout_ms: 5 }, { targets: null }],
  close_agent: [{}, { name: 1 }, { target: "nobody" }, { name: "nobody" }],
  send_input: [{}, { target: "nobody", message: "x" }, { target: "lead" }, { target: 1, message: "x" }],
  send_message: [{}, { target: "nobody", message: "x" }, { target: "lead", message: 1 }],
  followup_task: [{}, { target: "nobody", message: "x" }],
  get_agent_result: [{}, { target: 1 }, { target: "nobody" }],
  list_agents: [{ more: 1 }, []],
}

it.each(Object.keys(wrong))("refuses wrong arguments of %s", async tool => {
  const texts: Record<string, unknown> = {}
  for (const modelToolSurface of ["legacy", "lean"] as const) {
    const { inputs } = await play({ lead: wrong[tool]!.map(input => [tool, input as object] as const) }, {
      modelToolSurface, delegationMode: "proactive", progressiveToolDisclosure: false, leadSessionOptions: { maxTurns: 20 },
    })
    texts[modelToolSurface] = refusals(inputs).map(line => line.slice(0, 200))
  }
  expect(texts).toMatchSnapshot()
})
