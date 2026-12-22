import { beforeEach, expect, it } from "vitest"
import { sessionSystemInstructions } from "../../../packages/core/src/internal/rust-host/agent-session-system-instructions.ts"
import { managed } from "../collaboration-support.ts"
import { sourceDiagnostics } from "./source-diagnostics.ts"

beforeEach(sourceDiagnostics)

it("reads instructionsFor once and evaluates the name before the TypeError", () => {
  const order: string[] = []
  const input = {
    definition: { instructions: "Test" },
    team: {
      team: { get instructionsFor() { order.push("method"); return {} } },
      get name() { order.push("name"); return "member" },
    },
  } as unknown as Parameters<typeof sessionSystemInstructions>[0]
  expect(() => sessionSystemInstructions(input)).toThrow(new TypeError("team.team.instructionsFor is not a function"))
  expect(order).toEqual(["method", "name"])
})

it("reports the wait signal expression when awaiting a finished worker", async () => {
  const team = managed()
  await team.spawn({ name: "alice", task: "Check the source" })
  await team.awaitWorker("alice")
  let reads = 0
  const signal = { get throwIfAborted() { reads++; return {} } } as unknown as AbortSignal
  await expect(team.awaitWorker("alice", { signal })).rejects.toThrow(new TypeError("wait?.signal?.throwIfAborted is not a function"))
  expect(reads).toBe(1)
})
