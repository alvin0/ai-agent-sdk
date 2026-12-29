import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

type Event = "SessionStart" | "SubagentStart"
type Mode = "sync" | "zero" | "one" | "eight" | "throw"

function refuse(mode: Mode) {
  const refusal = { continue: false, stopReason: "no" } as const
  if (mode === "sync") return () => refusal
  if (mode === "zero") return () => Promise.resolve(refusal)
  if (mode === "throw") return () => { throw new Error("thrown start") }
  return async () => {
    for (let i = 0; i < (mode === "one" ? 1 : 8); i++) await Promise.resolve()
    return refusal
  }
}

async function burst(event: Event, mode: Mode, observe = false) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, instructions: "x", provider: "p", model: "gpt-6-luna", maxTurns: 9 })
  const team = createManagedAgentTeam({ registry, lead: agent("l"), workerTemplate: agent("w"),
    ...(observe && { onWorkerEvent: () => {} }),
    maxWorkers: 2, maxQueued: 0, progressUpdates: false,
    lifecycleHooks: { [event]: [{ handler: refuse(mode) }] } })
  const seen = []
  try {
    for (let i = 1; i <= 8; i++) {
      try { seen.push((await team.spawn({ name: "x" + i, task: "go" })).status) }
      catch (error) {
        expect((error as Error).message).toBe("managed agent team reached its 2-worker limit")
        seen.push("limit")
      }
    }
    await team.whenQuiet()
    return [event, mode, seen.join(" "), team.workers().map(worker => worker.status).join(" ")]
  } finally { await team.dispose() }
}

it.each([false, true])("holds start slots through a burst with worker event reader %s", async observe => {
  for (const event of ["SubagentStart", "SessionStart"] as const) {
    for (const mode of ["sync", "zero", "one", "eight", "throw"] as const) {
      const result = await burst(event, mode, observe)
      expect(result).toEqual([
        event, mode, "running running limit limit limit limit limit limit",
        mode === "throw" ? "completed completed" : "failed failed",
      ])
    }
  }
})
