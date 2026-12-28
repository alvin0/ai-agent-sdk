import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { gate, openScript } from "./team-script-fixture.ts"
import { Script } from "./upgrade-fixture"

async function outcome(operation: () => unknown) {
  try { return await operation() }
  catch (error) { return (error as Error).message }
}

async function disposed(hooks: "absent" | "empty" | "end") {
  const ends: string[] = []
  const handler = ({ reason }: { reason: string }) => { ends.push(reason) }
  const registry = hooks === "empty" ? {} : { SessionEnd: [{ handler }] }
  const lifecycleHooks = hooks === "absent" ? undefined : registry
  const { team } = openScript({}, { lifecycleHooks })
  const { lead } = team
  await lead.run("start")
  await team.dispose()
  const run = await outcome(async () => (await lead.run("again")).text)
  const stream = await outcome(async () => {
    const handle = lead.stream("more")
    for await (const event of handle) void event
    return (await handle.result).text
  })
  const inject = await outcome(() => lead.inject("input"))
  const pending = await outcome(async () => (await lead.runPending())?.text)
  const compact = await outcome(async () => { await lead.compact() })
  const reset = await outcome(() => lead.reset())
  await lead.close()
  return { ends, run, stream, inject, pending, compact, reset }
}

it("leaves a lead without a lifecycle registry usable after team disposal", async () => {
  expect(await disposed("absent")).toMatchInlineSnapshot(`
    {
      "compact": undefined,
      "ends": [],
      "inject": 7,
      "pending": "lead 4",
      "reset": undefined,
      "run": "lead 2",
      "stream": "lead 3",
    }
  `)
})

it("closes the lead once even with an empty lifecycle registry", async () => {
  expect([await disposed("empty"), await disposed("end")]).toMatchInlineSnapshot(`
    [
      {
        "compact": "agent session is closed",
        "ends": [],
        "inject": "agent session is closed",
        "pending": "agent session is closed",
        "reset": "agent session is closed",
        "run": "agent session is closed",
        "stream": "agent session is closed",
      },
      {
        "compact": "agent session is closed",
        "ends": [
          "close",
        ],
        "inject": "agent session is closed",
        "pending": "agent session is closed",
        "reset": "agent session is closed",
        "run": "agent session is closed",
        "stream": "agent session is closed",
      },
    ]
  `)
})

it("disposes during a lead request, detaches the lead and keeps workers silent", async () => {
  const active = gate(), release = gate()
  const { team, events, log } = openScript({ lead: [{ after() { active.open(); return release.passed() } }] })
  await team.spawn({ name: "worker", task: "Read." })
  await team.awaitWorker("worker")
  const { lead } = team
  const run = (input: string) => outcome(async () => (await lead.run(input)).text)
  const first = run("start")
  await active.passed()
  const disposal = team.dispose()
  release.open()
  await disposal
  const count = events.length, requests = log.length
  const runs = [await first, await run("second"), await run("third")]
  await team.dispose()
  await lead.close()
  const closed = await run("fourth")
  const workers = events.slice(count).filter(e => e.type === "team-timeline" && "member" in e && e.member === "worker")
  expect({ runs, closed, workers, requests: log.slice(requests) }).toMatchInlineSnapshot(`
    {
      "closed": "agent session is closed",
      "requests": [
        "lead 2: second",
        "lead 3: third",
      ],
      "runs": [
        "lead 1",
        "lead 2",
        "lead 3",
      ],
      "workers": [],
    }
  `)
})

it("closes a team owned by the runtime along with its lead", async () => {
  const model = new Script([])
  const runtime = await createAgentRuntime({ providers: [defineModelProviderPlugin({
    id: "fixture", family: "fixture", displayName: "Fixture", routes: ["fixture"],
    setup(registrar) { registrar.registerAdapter(model) },
  })] })
  const agent = runtime.agent({ id: "lead", instructions: "Lead.", model: { provider: "fixture", id: "gpt-6-luna" } })
  const team = runtime.team({ id: "active", members: [{ name: "lead", agent }] })
  await team.run("lead", "one")
  await runtime.close()
  const closed = await outcome(() => team.run("lead", "again"))
  expect({ closed, requests: model.requests.length }).toMatchInlineSnapshot(`
    {
      "closed": "Runtime is not accepting operations",
      "requests": 1,
    }
  `)
})

it("continues reporting the lead timeline to both observers after disposal", async () => {
  const { team, events } = openScript({})
  const reports: string[] = []
  const unsubscribe = team.team.subscribe(event => {
    if (event.type === "team-timeline") reports.push(event.kind)
  })
  await team.lead.run("one")
  await team.dispose()
  reports.length = 0
  events.length = 0
  await team.lead.run("two")
  await team.lead.run("three")
  unsubscribe()
  await team.lead.close()
  expect([reports, events.flatMap(e => e.type === "team-timeline" ? [e.kind] : [])]).toMatchInlineSnapshot(`
    [
      [
        "member-started",
        "model-requested",
        "member-settled",
        "member-started",
        "model-requested",
        "member-settled",
      ],
      [
        "member-started",
        "model-requested",
        "member-settled",
        "member-started",
        "model-requested",
        "member-settled",
      ],
    ]
  `)
})

it("does not cancel an independent conversation after a team wake has finished", async () => {
  const active = gate(), release = gate(), worker = gate()
  const { team } = openScript({
    lead: [undefined, undefined, { after() { active.open(); return release.passed() } }],
    w: [{ after: worker.passed }],
  })
  const start = team.lead.run("first")
  await team.spawn({ name: "w", task: "work" })
  await start
  const quiet = team.whenQuiet()
  worker.open()
  await quiet
  const pending = outcome(async () => (await team.lead.run("independent")).text)
  await active.passed()
  const disposal = team.dispose()
  release.open()
  await disposal
  expect(await pending).toMatchInlineSnapshot(`"lead 3"`)
  await team.lead.close()
})
