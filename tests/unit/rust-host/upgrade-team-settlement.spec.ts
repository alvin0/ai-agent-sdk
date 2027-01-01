import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { TeamSettlementUsage } from "@alvin0/ai-agent-sdk-core/agent"
import { openScript } from "./team-script-fixture"

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json")
const fixture = join(directory, "team_settlement.json")

function charge(runId: string): TeamSettlementUsage {
  return {
    runId,
    usage: {
      reported: { inputTokens: 5, outputTokens: 2, totalTokens: 9, cacheReadTokens: 3,
        cacheWriteTokens: 1, reasoningTokens: 2 },
      estimated: { inputTokens: 4, outputTokens: 3, totalTokens: 7 },
      budgetTokens: 12,
      authoritative: false,
      coverage: { logicalCalls: 2, attempts: 3, complete: 1, partial: 1, estimated: 1,
        missing: 0, notApplicable: 0, possiblyBilledAttemptsWithoutUsage: 1 },
    },
  }
}

async function settlements() {
  const { team, events } = openScript({}, { autoLeadCoordination: false })
  try {
    await team.spawn({ name: "reader", task: "Review." })
    await team.whenQuiet()
    events.length = 0
    const result = { kind: "completed", text: "found it" } as const
    team.team.recordOutcome("reader", { kind: "failed", message: "late", status: "timeout" }, charge("external-a"))
    team.team.recordOutcome("reader", result, charge("external-a"))
    team.team.recordOutcome("reader", result, charge("external-b"))
    return events.flatMap(event => event.type === "team-timeline" && event.kind === "worker-settled"
      ? [{ member: event.member, status: event.status, runId: event.runId, usage: event.usage }] : [])
  } finally {
    await team.dispose()
  }
}

async function admission() {
  const { team } = openScript({})
  try {
    const invalid = { name: "bad name", task: " ", context: "not-an-option" }
    await team.spawn(invalid as Parameters<typeof team.spawn>[0])
    throw new Error("invalid worker accepted")
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { name: error.name, message: error.message }
  } finally {
    await team.dispose()
  }
}

async function deadline() {
  const { team, log } = openScript({ lead: [["spawn_agent", { name: "alpha", task: "first" }], {}] }, {
    spawnTimeoutMs: 60, workerTemplate: undefined, workerFactory: () => new Promise(() => {}),
  })
  try {
    await team.run("hi")
    await team.whenQuiet()
    return log
  } finally {
    await team.dispose()
  }
}

it("publishes the supplied run id and report once per settlement", async () => {
  expect(await settlements()).toEqual(JSON.parse(readFileSync(fixture, "utf8")).settlements)
})
it("checks the managed worker name before task and context", async () => {
  expect(await admission()).toEqual(JSON.parse(readFileSync(fixture, "utf8")).admission)
})
it("reports a stalled worker factory through the lead's spawn tool deadline", async () => {
  expect(await deadline()).toEqual(JSON.parse(readFileSync(fixture, "utf8")).deadline)
})
async function reservations() {
  const { team } = openScript({}, { autoLeadCoordination: false })
  try {
    await team.spawn({ name: "reader", task: "Review." })
    await team.team.whenIdle("reader")
    await team.team.whenIdle("lead")
    const first = team.team.beginWait("lead", ["reader"])
    const second = team.team.beginWait("lead", ["reader"])
    function reverse() {
      try {
        team.team.beginWait("reader", ["lead"])()
        return "released"
      } catch (error) {
        if (!(error instanceof Error) || !("code" in error)) throw error
        return { code: error.code, message: error.message }
      }
    }
    const both = reverse()
    first()
    first()
    const one = reverse()
    second()
    return [both, one, reverse()]
  } finally {
    await team.dispose()
  }
}

it("holds overlapping wait reservations independently until each owner releases", async () => {
  expect(await reservations()).toEqual(JSON.parse(readFileSync(fixture, "utf8")).reservations)
})
