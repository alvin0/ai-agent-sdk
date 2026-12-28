import { expect, it } from "vitest"
import type { AgentTeamEvent } from "../../../packages/core/src/agent/index.ts"
import { gate, openScript, type Turn } from "./team-script-fixture.ts"

// What a caller reads when the team ends while it waits, and what observers read about a spawn. These
// rules come from the TypeScript implementation, and this file passes on its sources too.
const reason = new Error("the user closed the window")
const spawn = { name: "alpha", task: "Do alpha." }
const kinds = (events: readonly AgentTeamEvent[]) => events.map(event =>
  [event.type === "team-timeline" ? event.kind : event.type,
    "member" in event ? typeof event.member === "string" ? event.member : event.member.name : ""].join(" ").trim())

it.each<[string, (running: Promise<unknown>) => Turn]>([
  ["one that never ends", () => ({ after: () => new Promise(() => {}) })],
  ["one that ends later", running => ({ after: () => running })],
])("rejects a run that waits for its worker, %s", async (_, turn) => {
  const started = gate()
  const later = gate()
  const { after } = turn(later.passed())
  const { team } = openScript({ lead: [["spawn_agent", spawn]],
    alpha: [{ after: () => { started.open(); return after!() } }] })
  const run = team.run("Go.")
  const rejected = expect(run).rejects.toBe(reason)
  await started.passed()
  await new Promise(resolve => setTimeout(resolve, 20))
  const quiet = team.whenQuiet()
  const ended = team.dispose(reason)
  later.open()
  await rejected
  await expect(quiet).resolves.toBeUndefined()
  await ended
})

it("rejects a run and a spawn that the team took in the same moment", async () => {
  const first = openScript({}).team
  const run = expect(first.run("Go.")).rejects.toMatchObject({ name: "AgentRunError", message: reason.message })
  await first.dispose(reason)
  await run
  const second = openScript({}).team
  const spawned = expect(second.spawn(spawn)).rejects.toBe(reason)
  await second.dispose(reason)
  await spawned
})

it("lets an observer of the start give the lead a run of its own", async () => {
  const { team, events, log } = openScript({ lead: [] })
  await team.run("Go.")
  let own: Promise<unknown> | undefined
  team.team.subscribe(event => {
    if (event.type === "member-run-start") own ??= team.run("Mine.").then(({ text }) => text)
  })
  team.steer("More.")
  await team.whenQuiet()
  expect(await own).toBe("lead 2")
  expect(log).toHaveLength(2)
  expect(kinds(events).filter(kind => kind.startsWith("member-run"))).toEqual(["member-run-start lead"])
  await team.dispose()
})

it("tells observers about a worker when it has joined the team", async () => {
  const { team, events } = openScript({}, { autoLeadCoordination: false })
  await team.spawn(spawn)
  await team.awaitWorker("alpha")
  expect(kinds(events).slice(1, 9)).toEqual(["spawn-requested alpha", "member-attached alpha", "message-accepted",
    "member-started alpha", "spawn-accepted alpha", "model-requested alpha", "member-settled alpha",
    "worker-settled alpha"])
  await team.dispose()
})

it("tells observers only about the attempt when the setup of a worker fails", async () => {
  const { team, events } = openScript({}, {
    workerSessionOptionsFactory: () => Promise.reject(new Error("no credentials")) })
  await expect(team.spawn(spawn)).rejects.toThrow("no credentials")
  expect(kinds(events)).toEqual(["member-attached lead", "spawn-requested alpha", "spawn-rejected alpha",
    "spawn-failed alpha", "slot-released alpha"])
  await team.dispose()
})
