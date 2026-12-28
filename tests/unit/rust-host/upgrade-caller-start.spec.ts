import { expect, it } from "vitest"
import { defineAgent, ModelRegistry, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { batch, call, Script } from "./upgrade-fixture"

function makeTeam(event: "SessionStart" | "SubagentStart", replies: StreamChunk[][] = []) {
  const registry = new ModelRegistry(), model = new Script(replies)
  registry.registerAdapter(["p"], model)
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna", maxTurns: 9 })
  const team = createManagedAgentTeam({ registry, lead: agent("l"), workerTemplate: agent("w"),
    maxWorkers: 2, maxQueued: 0, progressUpdates: false,
    lifecycleHooks: { [event]: [{ handler: () => ({ continue: false, stopReason: "no" }) }] } })
  return { team, model }
}

it("holds the worker slot until the start refusal settles", async () => {
  const seen = []
  for (const event of ["SubagentStart", "SessionStart"] as const) {
    const { team } = makeTeam(event)
    try {
      for (const name of ["x1", "x2", "x3", "x4"]) {
        try { seen.push((await team.spawn({ name, task: "go" })).status) }
        catch (e) { seen.push((e as Error).message) }
      }
      await team.whenQuiet()
      seen.push(team.snapshot().members.map(m => [m.name, m.status]))
      seen.push((await team.spawn({ name: "next", task: "go" })).status)
      await team.whenQuiet()
    } finally { await team.dispose() }
  }
  expect(seen).toMatchInlineSnapshot(`
    [
      "running",
      "running",
      "managed agent team reached its 2-worker limit",
      "managed agent team reached its 2-worker limit",
      [
        [
          "l",
          "idle",
        ],
        [
          "x1",
          "failed",
        ],
        [
          "x2",
          "failed",
        ],
      ],
      "running",
      "running",
      "running",
      "managed agent team reached its 2-worker limit",
      "managed agent team reached its 2-worker limit",
      [
        [
          "l",
          "idle",
        ],
        [
          "x1",
          "failed",
        ],
        [
          "x2",
          "failed",
        ],
      ],
      "running",
    ]
  `)
})

it("delivers the last start refusal before the lead finishes", async () => {
  const spawn = (name: string) => batch(call(name, "spawn_agent", JSON.stringify({ name, task: "go" })))
  const { team, model } = makeTeam("SubagentStart", ["x1", "x2", "x3"].map(spawn))
  try {
    await team.run("hi")
    await team.whenQuiet()
    expect([model.requests.length, team.snapshot().members.map(m => [m.name, m.status])]).toMatchInlineSnapshot(`
      [
        4,
        [
          [
            "l",
            "idle",
          ],
          [
            "x1",
            "failed",
          ],
          [
            "x2",
            "failed",
          ],
          [
            "x3",
            "failed",
          ],
        ],
      ]
    `)
  } finally { await team.dispose() }
})
