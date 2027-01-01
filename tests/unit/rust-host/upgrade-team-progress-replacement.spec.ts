import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate, openScript } from "./team-script-fixture"

async function replace(next: object) {
  const worker = gate()
  const { team, events, inputs } = openScript({
    lead: [
      ["spawn_agent", { name: "alpha", task: "first" }],
      ["progress_updates", { interval_ms: 5000 }],
      ["progress_updates", next],
      { after: async () => { worker.open() }, call: ["wait_agents", { targets: ["alpha"] }] },
    ],
    alpha: [{ after: worker.passed }],
  })
  try {
    const { text } = await team.run("hi")
    await team.whenQuiet()
    const progress = events.flatMap(event =>
      event.type === "team-progress" ? [[event.phase, event.reason ?? null]] : [])
    const seen = inputs.filter(input => input.startsWith("= ")).slice(1, 3)
    return { text, progress, seen }
  } finally {
    worker.open()
    await team.dispose()
  }
}

async function sample() {
  const cases = [
    { interval_ms: 5000, targets: ["nobody"] }, { interval_ms: 5000, targets: ["alpha", "alpha"] },
    { interval_ms: 5000, targets: [] }, { interval_ms: 0 }, { interval_ms: "x" }, { stop: true },
    { interval_ms: 5000, targets: ["alpha"] },
  ]
  const rows = []
  for (const input of cases) rows.push({ input, ...await replace(input) })
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("stops stale progress schedules when parsing or resolving the replacement fails", async () => {
  const data = readFileSync(join(dirname(parity), "team_progress_replacement.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(data))
})
