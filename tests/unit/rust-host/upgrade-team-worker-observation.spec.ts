import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { openScript } from "./team-script-fixture"
import { sleep } from "./upgrade-fixture"

type Mode = "fast" | "lag" | "slow" | "once" | "never" | "errors"

function callback(mode: Mode, notices: [string, number][]) {
  const pending = new Promise<void>(() => {})
  return (_name: string, event: { type: string }) => {
    notices.push([event.type, performance.now()])
    if (mode === "fast") return
    if (mode === "lag") return sleep(500)
    if (mode === "never") return pending
    if (mode === "slow" || notices.length === 1) return sleep(1500)
    if (mode === "errors" && notices.length === 2) throw new Error("worker threw")
    if (mode === "errors" && notices.length === 3) return Promise.reject(new Error("worker rejected"))
    return undefined
  }
}

async function observe(mode: Mode) {
  const notices: [string, number][] = []
  const calls: Record<string, number> = {}
  async function mark(label: string) { calls[label] = performance.now() }
  const f = openScript({
    lead: [["spawn_agent", { name: "alpha", task: "first" }],
      { after: () => mark("lead"), call: ["wait_agents", { targets: ["alpha"] }] },
      { after: () => mark("summary") }],
    alpha: [{ after: () => mark("worker") }],
  }, {
    onWorkerEvent: callback(mode, notices),
  })
  try {
    const run = f.team.run("hi").then(async () => {
      await mark("answered")
      await f.team.whenQuiet()
      await mark("quiet")
    })
    await vi.advanceTimersByTimeAsync(30000)
    await run
    return { mode, calls, notices }
  } finally {
    await f.team.dispose()
  }
}

async function sample() {
  const result = []
  for (const mode of ["fast", "lag", "slow", "once", "never", "errors"] as const) {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
    try { result.push(await observe(mode)) }
    finally { vi.useRealTimers() }
  }
  return result
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("lets model requests start while worker events drain in order with one timeout per delivery", async () => {
  const expected = readFileSync(join(dirname(parity), "team_worker_observation.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
