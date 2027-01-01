import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { openScript } from "./team-script-fixture"
import { sleep } from "./upgrade-fixture"

async function extra(target: "lead" | "alpha", first: number, second: number, repeat: boolean) {
  const events: [string, number][] = []
  function onEvent(e: { type: string; member: string }) {
    if (e.member === target && e.type.startsWith("member-run-")) events.push([e.type, performance.now()])
  }
  const f = openScript({ [target]: [
    { after: () => sleep(first) }, { after: () => sleep(second) }, { after: () => sleep(450) },
  ] }, { team: { operationTimeoutMs: 700, onEvent } })
  const lead = target === "lead"
  const send = (message: string) => f.team.team.sendMessage({
    from: lead ? "alpha" : "lead", target, message, delivery: "wakeup",
  }).then(r => r.status, error => String(error))
  try {
    await f.team.spawn({ name: "alpha", task: "a", context: "fresh" })
    if (lead) await f.team.awaitWorker("alpha")
    const result = lead ? f.team.run("hi").then(r => r.text, error => String(error)) : undefined
    await vi.advanceTimersByTimeAsync(100)
    const sent = [await send("First.")]
    if (repeat) {
      await vi.advanceTimersByTimeAsync(300)
      sent.push(await send("Second."))
    }
    await vi.advanceTimersByTimeAsync(4000)
    return { sent, result: (await result) ?? null, events, log: f.log.filter(l => l.startsWith(target)) }
  } finally { await f.team.dispose() }
}

async function sample() {
  const timer = vi.spyOn(AbortSignal, "timeout").mockImplementation(delay => {
    const controller = new AbortController()
    setTimeout(() => controller.abort(new DOMException("The operation was aborted due to timeout", "TimeoutError")),
      delay)
    return controller.signal
  })
  const cases = []
  try {
    for (const target of ["lead", "alpha"] as const) {
      for (const [first, second, repeat] of [[1500, 10, false], [300, 600, false], [210, 300, true]] as const) {
        vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
        try { cases.push(await extra(target, first, second, repeat)) }
        finally { vi.useRealTimers() }
      }
    }
    return cases
  } finally { timer.mockRestore() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("charges a whole wake loop to one deadline, including time spent waiting for a busy lead or worker", async () => {
  const expected = readFileSync(join(dirname(parity), "team_deadline_busy.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
