import { expect, it } from "vitest"
import { openTeam } from "./callback-team-fixture.ts"

// An input starts a run for its own observer. The runs that the team starts
// itself report to the observer of the team, so no event arrives twice.
function observed(script: Parameters<typeof openTeam>[1], shown = ["agent-start"], onMemberStart?: () => void) {
  const log: string[] = []
  const starts = (source: string) => (member: string, event: { type: string }) => {
    if (shown.includes(event.type)) log.push(`${source} ${member}${event.type === "agent-start" ? "" : " end"}`)
  }
  const { team } = openTeam(() => ({}), script, {
    delegationMode: "proactive",
    onWorkerEvent: starts("worker"),
    team: {
      onAgentEvent: starts("team"),
      onEvent(event: { type: string; member?: unknown }) {
        if (event.type === "member-run-start") onMemberStart?.()
        if (event.type.startsWith("member-run")) log.push(`${event.type} ${String(event.member)}`)
      },
    },
  })
  const run = () => team.run("Go.", { onEvent: event => { starts("run")("lead", event) } })
  return { log, team, run }
}

it("reports a run of the lead to the observer of the run only", async () => {
  const { log, team, run } = observed([])
  await run()
  expect(log).toEqual(["run lead"])
  await team.dispose()
})

it("reports the later run of the lead to the observer of the team only", async () => {
  const { log, team, run } = observed([["spawn_agent", { task: "Check." }]])
  await run()
  expect(log).toEqual([
    "run lead", "worker worker_1", "member-run-start lead", "team lead", "member-run-end lead",
  ])
  await team.dispose()
})

it("shows the last event of a wake after its result", async () => {
  const { log, team, run } = observed([["spawn_agent", { task: "Check." }]], ["agent-end"])
  await run()
  await team.dispose()
  expect(log.filter(row => /lead/.test(row)).slice(-3))
    .toEqual(["member-run-start lead", "member-run-end lead", "team lead end"])
})

it("starts one run when an observer steers the lead at its start", async () => {
  let steered = false
  const { log, team, run } = observed([], ["agent-start"], () => {
    if (steered) return
    steered = true
    team.steer("One more thing.")
  })
  await run()
  log.length = 0
  team.steer("Go on.")
  await team.whenQuiet()
  expect(log).toEqual(["member-run-start lead", "team lead", "member-run-end lead"])
  await team.dispose()
})

it("tells the input of a worker from a wake", async () => {
  const { log, team, run } = observed([
    ["spawn_agent", { task: "Check." }], ["wait_agents", { targets: ["worker_1"] }],
    ["send_input", { target: "worker_1", message: "Again." }], ["wait_agents", { targets: ["worker_1"] }],
  ])
  await run()
  expect(log).toEqual(["run lead", "worker worker_1", "worker worker_1"])
  log.length = 0
  await team.team.sendMessage({ from: "lead", target: "worker_1", message: "Once more.", delivery: "wakeup" })
  await team.whenQuiet()
  expect(log.filter(row => row.endsWith("worker_1"))).toEqual([
    "member-run-start worker_1", "team worker_1", "member-run-end worker_1",
  ])
  await team.dispose()
})
