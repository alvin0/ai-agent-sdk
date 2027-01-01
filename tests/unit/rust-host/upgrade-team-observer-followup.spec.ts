import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { gate, openScript } from "./team-script-fixture"
import { sleep } from "./upgrade-fixture"

async function overlapping(interrupt: boolean) {
  const observed = gate()
  const times: [string, number][] = []
  const mark = async (name: string) => { times.push([name, performance.now()]) }
  const f = openScript({
    lead: [
      ["spawn_agent", { name: "alpha", task: "first" }],
      { after: observed.passed, call: ["send_input", { target: "alpha", message: "next", interrupt }] },
      ["wait_agents", { targets: ["alpha"] }], { after: () => mark("done") },
    ],
    alpha: [{}, { after: () => mark("second") }],
  }, {
    async onWorkerEvent(_name: string, event: { type: string }) {
      if (event.type !== "agent-end") return
      await mark("event")
      observed.open()
      await sleep(500)
    },
  })
  try {
    const answer = f.team.run("go").then(r => r.text, error => String(error))
    await vi.advanceTimersByTimeAsync(60000)
    const result = await answer
    const lead = f.log.filter(line => line.startsWith("lead "))
    const worker = f.log.filter(line => line.startsWith("alpha "))
    return { interrupt, result, times, lead, worker }
  } finally { await f.team.dispose() }
}

async function sample() {
  const rows = []
  for (const interrupt of [false, true]) {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
    try { rows.push(await overlapping(interrupt)) }
    finally { vi.useRealTimers() }
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("orders send_input arriving during the terminal worker observation", async () => {
  const expected = readFileSync(join(dirname(parity), "team_observer_followup.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
