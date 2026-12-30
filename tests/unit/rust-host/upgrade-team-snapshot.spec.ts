import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it, vi } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import {
  createManagedAgentTeam, type AgentTeamEvent, type TeamSnapshot, type TeamTimelineEvent,
} from "@alvin0/ai-agent-sdk-core/agent"
import { answer, fail, round, say, Script } from "./upgrade-fixture"

import { gate, openScript } from "./team-script-fixture"

function snapshot(view: TeamSnapshot) {
  const members = view.members.map(row => {
    const { name, role, status, attached, runs, activeRuns, modelCalls, usage } = row
    return { name, role, status, attached, runs, activeRuns, modelCalls, usage: usage ?? null }
  })
  return { schemaVersion: view.schemaVersion, depth: view.depth, members }
}

function setup(failed: boolean) {
  const first = round([say("ready")], "stop", {
    inputTokens: 20, outputTokens: 3, totalTokens: 25, cacheReadTokens: 8, cacheWriteTokens: 2, reasoningTokens: 1,
  })
  const model = new Script([failed ? fail(false) : first, answer("again"), answer("done")])
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], model)
  const define = (id: string) => defineAgent({
    id, provider: "offline", model: "gpt-6-luna", instructions: "Work.", compaction: false,
  })
  const events: TeamTimelineEvent[] = []
  const team = createManagedAgentTeam({
    registry, lead: define("lead"), workerTemplate: define("worker"), progressiveToolDisclosure: false,
    team: { onEvent: event => { if (event.type === "team-timeline") events.push(event) } },
  })
  return { team, events }
}

async function example(failed: boolean) {
  const { team, events } = setup(failed)
  try {
    const opened = team.team.snapshot()
    await team.spawn({ name: "alpha", task: "Review" })
    await team.awaitWorker("alpha")
    await team.whenQuiet()
    const settled = team.team.snapshot()
    await team.team.followup("lead", "alpha", "again")
    await team.whenQuiet()
    const woken = team.team.snapshot()
    await team.closeWorker("alpha")
    const closed = team.team.snapshot()
    const bills = events.flatMap(event => event.kind === "worker-settled"
      ? [{ member: event.member, status: event.status, usage: event.usage ?? null, identified: !!event.runId }] : [])
    expect(events.every(event => event.teamId === opened.teamId)).toBe(true)
    return { failed, snapshots: [opened, settled, woken, closed].map(snapshot), bills }
  } finally { await team.dispose() }
}

async function wake() {
  const { team, log, inputs, events } = openScript({})
  const requests = () => log.filter(line => line.startsWith("lead ")).length
  try {
    team.team.wake("lead", "host")
    await team.whenQuiet()
    const empty = requests()
    await team.spawn({ name: "alpha", task: "Go" })
    await team.awaitWorker("alpha")
    await team.whenQuiet()
    await team.team.sendMessage({ from: "alpha", target: "lead", message: "reviewed", delivery: "quiet" })
    await team.whenQuiet()
    const quiet = requests()
    team.team.wake("lead", "host")
    await team.whenQuiet()
    const first = requests()
    team.team.wake("lead", "host")
    await team.whenQuiet()
    const reasons = events.flatMap(event =>
      event.type === "team-timeline" && event.kind === "member-started" && event.member === "lead"
        ? [event.activation.source] : [])
    return { empty, quiet, first, final: requests(), delivered: inputs.filter(text => text === "reviewed"), reasons }
  } finally { await team.dispose() }
}

function trace(event: AgentTeamEvent, events: string[]) {
  switch (event.type) {
    case "member-attached": case "member-linked": events.push(event.type + " " + event.member.name); break
    case "message-accepted": events.push(event.type + " " + event.message.target); break
    case "member-run-end": case "member-run-start": case "member-run-error": case "member-run-cancelled":
      events.push(event.type + " " + event.member); break
    case "team-disposed": events.push(event.type); break
    default: break
  }
}

function limits(reason: string) {
  return {
    minIntervalMs: 10, maxIntervalMs: 100, maxReports: reason === "max-reports" ? 1 : 3,
    maxDurationMs: reason === "max-duration" ? 5 : 1000,
    stalledIntervals: 1, stallFloorMs: 500, maxConsecutiveFailures: 1,
  }
}

async function progress(reason: string) {
  const hold = gate()
  const reports: unknown[] = []
  const events: string[] = []
  const agents: string[] = []
  const workers: string[] = []
  const { team } = openScript({
    lead: [["spawn_agent", { task: "wait", name: "alpha" }], ["progress_updates", { interval_ms: 20 }],
      { text: "Waiting." }, { text: "Reviewed." }],
    alpha: [{ after: hold.passed, text: "Done." }],
  }, {
    progressUpdates: limits(reason),
    onWorkerEvent: (member: string, event: { type: string }) => {
      if (event.type === "agent-end") workers.push(member)
    },
    team: {
      onAgentEvent: (member: string, event: { type: string }) => {
        if (event.type === "agent-end") agents.push(member)
      },
      onEvent: (event: AgentTeamEvent) => {
        trace(event, events)
        if (event.type !== "team-progress") return
        const { phase, reason: end, reportsSent, targets, members } = event
        reports.push({ phase, end, reportsSent, targets,
          members: members.map(({ name, role, status, toolCalls }) => ({ name, role, status, toolCalls })) })
        if (reason === "delivery-failed") throw Error("sink closed")
      },
    },
  })
  const run = team.run("Spawn and report progress")
  void run.catch(() => undefined)
  try {
    await vi.waitFor(() => {
      expect(team.progressUpdates().active).toBe(true)
      expect(team.lead.isRunning).toBe(false)
    }, { interval: 1 })
    const { intervalMs, targets } = team.progressUpdates()
    if (reason === "host") team.stopProgressUpdates()
    else if (reason !== "settled") await vi.advanceTimersByTimeAsync(30)
    hold.open()
    await run
    const { active, reportsSent, reason: end } = team.progressUpdates()
    return { reason, intervalMs, targets, active, reportsSent, end, reports, agents, workers, events }
  } finally { hold.open(); await team.dispose() }
}

async function progressCases() {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  try {
    const cases = []
    for (const reason of ["host", "settled", "max-reports", "max-duration", "delivery-failed"]) {
      cases.push(await progress(reason))
    }
    return cases
  } finally { vi.useRealTimers() }
}

async function exercise() {
  return { rows: [await example(false), await example(true)], wake: await wake(), progress: await progressCases() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "team_snapshot.json"), "utf8"))
it("retains the member snapshot and a separate usage record for every settlement", async () => {
  expect(await exercise()).toEqual(expected)
})
