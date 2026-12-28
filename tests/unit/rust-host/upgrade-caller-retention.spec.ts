import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

function open() {
  const log: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  const team = createManagedAgentTeam({ registry, lead: agent("l"), workerTemplate: agent("w"),
    progressUpdates: false, maxRetainedWorkers: 1, lifecycleHooks: { SessionEnd: [{
      handler: input => { log.push("end " + input.reason) },
    }] } })
  team.team.subscribe(event => { log.push(event.type === "team-timeline" ? event.kind : event.type) })
  async function spawn(name: string) {
    await team.spawn({ name, task: "go" })
    await team.whenQuiet()
  }
  return { team, spawn, log }
}

it("announces admission before closing a worker over the retention limit", async () => {
  const { team, spawn, log } = open()
  try {
    await spawn("one")
    log.length = 0
    await spawn("two")
    expect([log, team.workers().map(w => w.name)]).toMatchInlineSnapshot(`
      [
        [
          "spawn-requested",
          "member-attached",
          "message-accepted",
          "member-started",
          "spawn-accepted",
          "member-closed",
          "end close",
          "model-requested",
          "member-settled",
          "worker-settled",
          "slot-released",
          "message-accepted",
          "notice-delivered",
        ],
        [
          "two",
        ],
      ]
    `)
  } finally { await team.dispose() }
})

it("retains the closed record of a detached worker without calling its SessionEnd", async () => {
  const { team, spawn, log } = open()
  await spawn("one")
  team.team.detach("one")
  await team.run("sum")
  log.length = 0
  await team.dispose()
  const workers = team.workers().map(w => [w.name, w.status, w.result?.text])
  const snapshot = team.snapshot().members.map(m => [m.name, m.attached, m.status])
  expect([log, workers, snapshot]).toMatchInlineSnapshot(`
    [
      [
        "end close",
      ],
      [
        [
          "one",
          "closed",
          "ok",
        ],
      ],
      [
        [
          "l",
          true,
          "idle",
        ],
        [
          "one",
          false,
          "completed",
        ],
      ],
    ]
  `)
})
