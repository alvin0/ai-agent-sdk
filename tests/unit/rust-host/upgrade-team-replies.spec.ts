// What several control calls of one reply do together. Each text is what 0.1.19 gives.
import { setTimeout as sleep } from "node:timers/promises"
import { expect, it } from "vitest"
import { defineTool, ToolRegistry } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, told, type Script } from "./team-script-fixture.ts"

const bySurface = async <T,>(act: (options: { modelToolSurface: "legacy" | "lean" }) => Promise<T>) =>
  ({ legacy: await act({ modelToolSurface: "legacy" }), lean: await act({ modelToolSurface: "lean" }) })
const tool = (name: string, execute: () => Promise<string>, parallel = true) => defineTool({
  name, description: name, parameters: { type: "object", properties: {} }, parse: () => ({}),
  isConcurrencySafe: () => parallel, execute,
})

async function play(script: Script, options: object, act: (team: ReturnType<typeof openScript>["team"]) => unknown) {
  const run = openScript(script, options)
  try { await act(run.team) } finally { await run.team.dispose() }
  return run
}

const results = (inputs: readonly string[]) => inputs.filter(line => line.startsWith("= ")).map(line => line
  .replace(/"messageId":\s*"[^"]*"/, '"messageId":"ID"').replace(/"conversationId":\s*"[^"]*"/g, '"conversationId":"ID"')
  .replace(/,"guidance":".*?[^\\]"/, "").replace(/"waitedMs":\s*\d+/, '"waitedMs":0').replace(/\s+/g, " "))

it("lets a wait of the same reply join the worker that the reply starts", async () => {
  const spawn = (name: string) => ["spawn_agent", { name, task: "work " + name }] as const
  expect(await bySurface(async options => {
    const { log, inputs } = await play({
      lead: [{ calls: [spawn("w"), spawn("v"), ["wait_agents", { targets: ["v", "w"] }]] }],
    }, options, team => team.run("go"))
    return [log.filter(line => line.startsWith("lead")).length, results(inputs).at(-1)]
  })).toMatchInlineSnapshot(`
    {
      "lean": [
        2,
        "= {"results":[{"target":"w","status":"completed","result":"w 1"},{"target":"v","status":"completed","result":"v 1"}],"timed_out":false}",
      ],
      "legacy": [
        2,
        "= { "agents": [ { "name": "w", "agentId": "w", "kind": "local", "conversationId":"ID", "role": "peer", "status": "idle", "protocol": "in-process", "deliveries": [ "quiet", "wakeup" ] }, { "name": "v", "agentId": "v", "kind": "local", "conversationId":"ID", "role": "peer", "status": "idle", "protocol": "in-process", "deliveries": [ "quiet", "wakeup" ] } ], "results": [ { "worker": "w", "status": "completed", "text": "w 1" }, { "worker": "v", "status": "completed", "text": "v 1" } ], "settled": [ "v", "w" ], "timedOut": false, "waitedMs":0 }",
      ],
    }
  `)
})

it("lets a reply start a worker and one that depends on it", async () => {
  const { log } = await play({ lead: [{ calls: [["spawn_agent", { name: "w", task: "work w" }],
    ["spawn_agent", { name: "v", task: "work v", dependsOn: ["w"] }]] }],
  }, { modelToolSurface: "legacy" }, team => team.run("go"))
  expect(log.filter(line => line.startsWith("v 1"))).toMatchInlineSnapshot(`
    [
      "v 1: from lead: | work v | from lead: | Dependency result data: worker addresses are routing metadata. Preserve source identifiers supplied in payloads; an absent payload supplies no evidence identifiers.
    - worker address 'w' finished. Full result payload:
    w 1",
    ]
  `)
})

it("shows a worker of the same reply in the roster and in its result", async () => {
  expect(await bySurface(async options => results((await play({ lead: [{ calls: [
    ["spawn_agent", { name: "w", task: "work w" }],
    options.modelToolSurface === "legacy" ? ["list_agents", {}] : ["get_agent_result", { target: "w" }]] }],
  }, options, team => team.run("go"))).inputs).at(-1))).toMatchInlineSnapshot(`
    {
      "lean": "= { "name": "w", "agentId": "w", "kind": "local", "conversationId":"ID", "role": "peer", "status": "running", "protocol": "in-process", "deliveries": [ "quiet", "wakeup" ], "result": null }",
      "legacy": "= [ { "name": "lead", "agentId": "lead", "kind": "local", "conversationId":"ID", "role": "lead", "status": "running", "protocol": "in-process", "deliveries": [ "quiet", "wakeup" ] }, { "name": "w", "agentId": "w", "kind": "local", "conversationId":"ID", "role": "peer", "status": "running", "protocol": "in-process", "deliveries": [ "quiet", "wakeup" ] } ]",
    }
  `)
})

it("runs controls beside the tools of the application", async () => {
  const order: string[] = []
  const tools = new ToolRegistry()
  tools.register(tool("look", async () => { order.push("look"); await sleep(60); order.push("looked"); return "seen" }))
  const { log } = await play({
    lead: [{ calls: [["look", {}], ["spawn_agent", { name: "w", task: "work w" }], ["wait_agents", { targets: ["w"] }]] }],
    w: [{ after: async () => { order.push("w"); await sleep(5) } }],
  }, { modelToolSurface: "legacy", inheritLeadTools: false, leadSessionOptions: { tools },
    team: { onEvent: (event: { type: string; kind?: string }) => { if (event.kind === "worker-settled") order.push("w done") } },
  }, team => team.run("go"))
  expect(order).toEqual(["look", "w", "w done", "looked"])
  expect(log.filter(line => line.startsWith("lead"))).toHaveLength(2)
})

it("reads a report that arrives while a tool runs with the results of that tool", async () => {
  const tools = new ToolRegistry()
  tools.register(tool("look", async () => { await sleep(60); return "seen" }))
  const { log } = await play({
    lead: [{ calls: [["spawn_agent", { name: "w", task: "work w" }], ["look", {}]] }],
  }, { modelToolSurface: "legacy", inheritLeadTools: false, leadSessionOptions: { tools } }, team => team.run("go"))
  expect(log.filter(line => line.startsWith("lead")).map(line => line.replace(/= \{[^]*?\} \|/, "= started |")))
    .toMatchInlineSnapshot(`
      [
        "lead 1: go",
        "lead 2: = started | = seen | from w: | notice(w completed w 1)",
      ]
    `)
})

it("offers the controls of a lazy team in the reply that starts its first worker", async () => {
  const { inputs } = await play({ lead: [
    { calls: [["wait_agents", { targets: ["w"] }], ["spawn_agent", { name: "w", task: "work w" }],
      ["wait_agents", { targets: ["w"] }], ["close_agent", { target: "w" }]] },
  ] }, { modelToolSurface: "lean", progressiveToolDisclosure: true }, team => team.run("go"))
  expect(results(inputs).map(line => line.slice(0, 160))).toMatchInlineSnapshot(`
    [
      "= [UNKNOWN_TOOL] no tool named "wait_agents" is available",
      "= {"target":"w","status":"running"}",
      "= {"results":[{"target":"w","status":"completed","result":"w 1"}],"timed_out":false}",
      "= {"target":"w","closed":true}",
    ]
  `)
})

it("gives a report to the wait that opened first", async () => {
  const { log, inputs } = await play({
    lead: [{ calls: [["spawn_agents", { tasks: [{ name: "w", task: "work w" }], join: true }],
      ["wait_agents", { targets: ["w"] }]] }],
    w: [{ after: () => sleep(20) }],
  }, { modelToolSurface: "lean", progressiveToolDisclosure: false }, team => team.run("go"))
  expect(results(inputs)).toMatchInlineSnapshot(`
    [
      "= {"workers":[{"target":"w","status":"running"}],"coverage":{"completed":1,"failed":[],"pending":[],"deficit":[]},"timed_out":false,"results":[{"target":"w","status":"completed","result":"w 1"}],"omitted":[]}",
      "= {"results":[],"timed_out":false}",
    ]
  `)
  expect(log.filter(line => line.startsWith("lead"))).toHaveLength(2)
})

it("refuses an interrupt without the right and starts nothing", async () => {
  const hold = gate()
  const { inputs, events } = await play({
    lead: [["spawn_agent", { name: "w", task: "work w" }], ["send_input", { target: "w", message: "stop", interrupt: true }]],
    w: [{ after: hold.passed }],
  }, { modelToolSurface: "lean", allowModelWorkerCancellation: false }, async team => {
    const run = team.run("go")
    await expect.poll(() => team.workers().length).toBe(1)
    setTimeout(hold.open, 30)
    await run
  })
  expect(results(inputs).at(-1)).toMatchInlineSnapshot(`"= {"target":"w","accepted":false,"error":"The host protects unfinished work."}"`)
  expect(told(events, "member-started").filter(line => line.includes(" w "))).toEqual(["member-started w initial lead"])
})

it("tells the lead about a worker that it closes and starts again in one reply", async () => {
  const { log } = await play({ lead: [["spawn_agent", { name: "w", task: "work w" }],
    { after: () => sleep(40), calls: [["close_agent", { target: "w" }], ["spawn_agent", { name: "w", task: "work w" }]] }],
  w: [undefined, { after: () => sleep(20) }] }, { modelToolSurface: "lean" }, team => team.run("go"))
  expect(log.filter(line => line.startsWith("lead")).map(line => line.replace(/= \{.*?\} \|/g, "= done |"))).toMatchInlineSnapshot(`
    [
      "lead 1: go",
      "lead 2: = {"target":"w","status":"running"}",
      "lead 3: = done | = done | notice(w completed w 1)",
      "lead 4: from w: | notice(w completed w 2)",
    ]
  `)
})
