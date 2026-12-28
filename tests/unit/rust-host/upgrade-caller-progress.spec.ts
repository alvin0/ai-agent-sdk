import { expect, it, vi } from "vitest"
import { defineAgent, ModelRegistry, type GenerateOptions } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam, type TeamProgressOptions } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, Script } from "./upgrade-fixture"

async function updates(bounds: TeamProgressOptions) {
  let finish!: () => void
  const gate = new Promise<void>(resolve => { finish = resolve })
  class Worker extends Script {
    override async *stream(request: GenerateOptions) {
      if (!request.system?.includes("You are managed worker")) {
        yield* super.stream(request)
        return
      }
      await gate
      yield* answer("verified")
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Worker([
    batch(call("a", "spawn_agent", '{"task":"check"}')),
    batch(call("b", "progress_updates", '{"interval_ms":20}')),
  ]))
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna" })
  const team = createManagedAgentTeam({ registry, lead: agent("lead"), workerTemplate: agent("worker"),
    progressUpdates: { minIntervalMs: 10, maxIntervalMs: 100, ...bounds } })
  let reports = 0
  team.team.subscribe(event => {
    if (event.type !== "team-progress" || event.phase !== "report") return
    reports++
    if (bounds.maxConsecutiveFailures) throw Error("delivery")
  })
  const result = team.run("check")
  try {
    await vi.waitFor(() => {
      expect(team.progressUpdates().active).toBe(true)
      expect(team.lead.isRunning).toBe(false)
    }, { interval: 1 })
    const interval = team.progressUpdates().intervalMs
    await vi.advanceTimersByTimeAsync(160)
    return [interval, reports, team.progressUpdates().reason]
  } finally {
    finish()
    await result
    await team.dispose()
  }
}

it("applies progress intervals, cutoffs and consecutive delivery failures", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] })
  try {
    const results = []
    for (const bounds of [
      { minIntervalMs: 35 }, { maxIntervalMs: 15 }, { maxDurationMs: 34 }, { maxReports: 2 },
      { stalledIntervals: 2, stallFloorMs: 1 }, { stalledIntervals: 2, stallFloorMs: 90 },
      { maxConsecutiveFailures: 1 }, { maxConsecutiveFailures: 4 },
    ]) results.push(await updates(bounds))
    expect(results).toMatchInlineSnapshot(`
      [
        [
          35,
          4,
          undefined,
        ],
        [
          15,
          10,
          undefined,
        ],
        [
          20,
          1,
          "max-duration",
        ],
        [
          20,
          2,
          "max-reports",
        ],
        [
          20,
          1,
          "stalled",
        ],
        [
          20,
          4,
          "stalled",
        ],
        [
          20,
          1,
          "delivery-failed",
        ],
        [
          20,
          4,
          "delivery-failed",
        ],
      ]
    `)
  } finally { vi.useRealTimers() }
}, 30_000)
