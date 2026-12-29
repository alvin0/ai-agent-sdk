import { expect, it } from "vitest"
import { openScript } from "./team-script-fixture.ts"

const task = { name: "worker", task: "Read worker", context: "fresh" as const }

it.each([0, 1, 8])("delivers mail accepted in a start hook after %i awaits", async turns => {
  const seen: string[] = []
  const { team, log } = openScript({}, { lifecycleHooks: { SubagentStart: [{ async handler() {
    seen.push("start")
    for (let index = 0; index < turns; index++) await Promise.resolve()
    await team.team.sendMessage({ from: "lead", target: "worker", message: "during start", delivery: "quiet" })
    seen.push("sent")
  } }] } })
  try {
    await team.spawn(task)
    seen.push("admitted")
    await team.awaitWorker("worker")
    expect(seen).toEqual(["admitted", "start", "sent"])
    expect(log).toEqual(["worker 1: from lead: | Read worker | from lead: | during start"])
  } finally { await team.dispose() }
})

it("notifies both idle observers of the same generation before its settlement mail", async () => {
  const { team } = openScript({})
  try {
    await team.spawn(task)
    await team.awaitWorker("worker")
    const before = team.team.messages().length
    await team.team.followup("lead", "worker", "next")
    const observe = async () => {
      await team.team.whenIdle("worker")
      return team.team.messages().length - before
    }
    expect(await Promise.all([observe(), observe()])).toEqual([1, 1])
    await team.whenQuiet()
    expect(team.team.messages().length - before).toBe(2)
  } finally { await team.dispose() }
})

it("groups consecutive host sends before opening the next worker request", async () => {
  const { team, log } = openScript({ lead: [["spawn_agent", { name: "alpha", task: "Do alpha." }]] })
  try {
    await team.run("Go.")
    for (const message of ["One.", "Two.", "Three."]) {
      await team.team.sendMessage({ from: "lead", target: "alpha", message, delivery: "wakeup" })
    }
    await team.whenQuiet()
    expect(log.filter(line => line.startsWith("alpha")).slice(1)).toEqual([
      "alpha 2: from lead: | One. | from lead: | Two. | from lead: | Three.",
    ])
  } finally { await team.dispose() }
})
