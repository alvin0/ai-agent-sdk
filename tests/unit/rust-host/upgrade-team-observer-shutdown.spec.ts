import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { openScript } from "./team-script-fixture"
import { sleep } from "./upgrade-fixture"

type Mode = "close" | "interrupt" | "dispose"

async function run(mode: Mode, held: string) {
  const notices: [string, number][] = []
  const { team } = openScript({
    lead: [["send_input", { target: "alpha", message: "next", interrupt: true }],
      ["wait_agents", { targets: ["alpha"] }], {}],
    alpha: [{}, {}],
  }, {
    async onWorkerEvent(_name: string, event: { type: string }) {
      notices.push([event.type, performance.now()])
      if (event.type === held) await sleep(500)
    },
  })
  try {
    await team.spawn({ name: "alpha", task: "first", context: "fresh" })
    await vi.advanceTimersByTimeAsync(100)
    const action = { close: () => team.closeWorker("alpha"), interrupt: () => team.run("go"),
      dispose: () => team.dispose() }
    const result = action[mode]()
    const settled = result.then(() => performance.now(), error => String(error))
    await vi.advanceTimersByTimeAsync(60000)
    return { mode, held, settled: await settled, notices }
  } finally { await team.dispose() }
}

async function sample() {
  const rows = []
  for (const mode of ["close", "interrupt", "dispose"] as const) {
    for (const held of ["step-end","agent-end"]) {
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
      try { rows.push(await run(mode, held)) }
      finally { vi.useRealTimers() }
    }
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("settles close, interrupt and dispose while delivering the final worker events", async () => {
  const expected = readFileSync(join(dirname(parity), "team_observer_shutdown.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
