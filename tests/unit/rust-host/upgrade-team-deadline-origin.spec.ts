import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { openScript } from "./team-script-fixture"
import { sleep } from "./upgrade-fixture"

async function followup(first: number, many = false) {
  const f = openScript({
    lead: [
      ["spawn_agent", { name: "alpha", task: "first" }],
      ["send_input", { target: "alpha", message: "More." }],
      ...(many ? [["send_input", { target: "alpha", message: "Another." }] as const] : []),
      ["wait_agents", { targets: ["alpha"] }],
    ],
    alpha: [{ after: () => sleep(first) }, { after: () => sleep(500) }],
  }, { workerTimeoutMs: 1000 })
  try {
    const end = f.team.run("hi").then(r => r.text, error => String(error))
    await vi.advanceTimersByTimeAsync(2200)
    const result = await end
    await f.team.whenQuiet()
    const workers = f.team.workers().map(w => [w.name, w.status])
    const log = f.log.filter(line => line.startsWith("lead"))
    const worker = f.log.filter(line => line.startsWith("alpha"))
    return { result, workers, log, worker }
  } finally { await f.team.dispose() }
}

async function blocked() {
  const f = openScript({
    lead: [
      ["spawn_agent", { name: "alpha", task: "first" }],
      ["send_input", { target: "alpha", message: "Next." }],
      ["wait_agents", { targets: ["alpha"] }],
    ],
  }, {
    workerTimeoutMs: 1000, observerTimeoutMs: 2000,
    onWorkerEvent(_name: string, event: { type: string }) {
      if (event.type === "agent-end") return sleep(1400)
      return undefined
    },
  })
  try {
    const end = f.team.run("hi").then(r => r.text, error => String(error))
    const status = () => f.team.workers().map(w => [w.name, w.status])
    await vi.advanceTimersByTimeAsync(1100)
    const during = status()
    await vi.advanceTimersByTimeAsync(3000)
    const answer = await end
    const log = f.log.filter(line => line.startsWith("lead"))
    return { during, answer, after: status(), log }
  } finally { await f.team.dispose() }
}

async function wake(first: number) {
  const events: string[] = []
  function onEvent(e: { type: string }) {
    if (e.type === "member-run-cancelled") events.push(e.type)
  }
  const f = openScript({ alpha: [{ after: () => sleep(first) }, {}] }, { team: { operationTimeoutMs: 700, onEvent } })
  try {
    await f.team.spawn({ name: "alpha", task: "a", context: "fresh" })
    await vi.advanceTimersByTimeAsync(100)
    const sent = await f.team.team.sendMessage({
      from: "lead", target: "alpha", message: "Mail.", delivery: "wakeup",
    }).then(r => r.status, error => String(error))
    await vi.advanceTimersByTimeAsync(800)
    const during = events.slice()
    await vi.advanceTimersByTimeAsync(1700)
    return { sent, during, events, log: f.log.filter(l => l.startsWith("alpha")) }
  } finally { await f.team.dispose() }
}

async function sample() {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  const timer = vi.spyOn(AbortSignal, "timeout").mockImplementation(delay => {
    const controller = new AbortController()
    setTimeout(() => controller.abort(new DOMException("The operation was aborted due to timeout", "TimeoutError")),
      delay)
    return controller.signal
  })
  try {
    return {
      follow: await followup(900), early: await followup(250), multiple: await followup(900, true),
      blocked: await blocked(), wake: await wake(1500), quick: await wake(210),
    }
  } finally {
    timer.mockRestore()
    vi.useRealTimers()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("measures the deadline of an accepted task or wake from the time of acceptance", async () => {
  const expected = readFileSync(join(dirname(parity), "team_deadline_origin.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
