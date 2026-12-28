import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture"

async function refused(level: "lead" | "worker" | "tool") {
  const h = { handler() { return { continue: false, stopReason: "refused" } } }
  const lifecycleHooks = level === "lead" ? { UserPromptSubmit: [h] } : { SubagentStart: [h] }
  const { team } = openScript({ lead: [["spawn_agent", { name: "a", task: "do this" }]] },
    { lifecycleHooks, progressiveToolDisclosure: true, maxWorkers: 2, maxQueued: 0 })
  const errors = []
  try {
    if (level === "worker") {
      await team.spawn({ name: "a", task: "do this" })
    } else {
      for (const text of ["hi", "again"]) {
        try { await team.run(text) } catch (error) { errors.push((error as Error).message) }
      }
    }
    await team.whenQuiet()
    return [errors, team.snapshot().members.map(m => [m.name, m.status, m.activeRuns])]
  } finally { await team.dispose() }
}

it("ends each run refused during admission", async () => {
  expect([await refused("lead"), await refused("worker"), await refused("tool")]).toMatchInlineSnapshot(`
    [
      [
        [
          "refused",
          "refused",
        ],
        [
          [
            "lead",
            "failed",
            0,
          ],
        ],
      ],
      [
        [],
        [
          [
            "lead",
            "idle",
            0,
          ],
          [
            "a",
            "failed",
            0,
          ],
        ],
      ],
      [
        [],
        [
          [
            "lead",
            "idle",
            0,
          ],
          [
            "a",
            "failed",
            0,
          ],
        ],
      ],
    ]
  `)
})
