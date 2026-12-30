import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { gate, openScript } from "./team-script-fixture"

async function observerClose(cancel: boolean) {
  const blocked = gate()
  const model = gate()
  const events: string[] = []
  let started = false
  const { team } = openScript({
    lead: [["spawn_agent", { task: "send", name: "alpha" }], { text: "Waiting." }, { text: "Done." }],
    alpha: [{ after: async () => { started = true; if (cancel) await model.passed() }, text: "Worker" }],
  }, {
    observerTimeoutMs: 40,
    onWorkerEvent: async (_member: string, event: { type: string }) => {
      if (event.type !== "agent-end") return
      events.push("end")
      await blocked.passed()
      events.push("released")
    },
  })
  const run = team.run("Spawn")
  void run.catch(() => undefined)
  await vi.waitFor(() => expect(cancel ? started : events.includes("end")).toBe(true), { interval: 1 })
  const dispose = team.dispose().then(() => { events.push("disposed") })
  model.open()
  await vi.advanceTimersByTimeAsync(5)
  const early = events.slice()
  await vi.advanceTimersByTimeAsync(50)
  const late = events.slice()
  blocked.open()
  await vi.advanceTimersByTimeAsync(1000)
  await dispose
  return { cancel, early, late, events }
}

async function observerCases() {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  try { return [await observerClose(false), await observerClose(true)] }
  finally { vi.useRealTimers() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const reference = join(dirname(parity), "team_observer_close.json")
it("waits only for a worker end delivery started by disposal", async () => {
  expect(await observerCases()).toEqual(JSON.parse(readFileSync(reference, "utf8")))
})
