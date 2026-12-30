import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { bare, batch, call, fixture, tool } from "./upgrade-fixture"

const limits = {
  maxTotalTokens: 90, finalReportReserveTokens: 6, finalizeSteps: 2, maxTurnDurationMs: 5000,
  modelTimeoutMs: 4200, modelIdleTimeoutMs: 3100, maxModelResponseBytes: 300000,
  maxModelStreamEvents: 50, maxToolResultBytes: 8000, maxToolDurationMs: 1900,
  maxParallelToolCalls: 3, maxConsecutiveToolErrors: 5, consecutiveToolErrorWarningAt: 2,
  repeatToolWarningAt: 2, repeatToolLimit: 4, toolCycleWarningAt: 3, toolCycleLimit: 5,
  maxToolCycleLength: 8, maxToolResultTokens: 240, onExhausted: "continue",
}
const ledger = { maxModelCalls: 8, maxAttemptsPerCall: 2, maxToolCalls: 6, maxSerializedBytes: 200000 }

async function run(session: object, maxToolCalls = 8, scenario = "plain") {
  let executed = 0
  function execute() {
    ++executed
    if (scenario === "failed") throw new Error("broken")
    return executed
  }
  const replies = scenario === "cycle"
    ? ["a", "b", "c", "d", "e"].map((id, n) => batch(call(id, "t", JSON.stringify({ n: n % 2 }))))
    : [batch(call("a")), batch(call("b")), batch(call("c"))]
  const def = { tools: [tool(execute)], maxToolCalls, maxTurns: scenario === "step" ? 1 : 8 }
  const task = await fixture({ replies, def, session })
  const finish = await task.run().then(result => bare(result).outcome.reason, (error: Error) => error.message)
  const choices = task.model.requests.map(r => r.toolChoice ?? null)
  return { finish, choices, executed }
}

async function exercise() {
  const outcomes = [
    await run({ runtimeLimits: limits, ledgerLimits: ledger }),
    await run({ runtimeLimits: { maxTotalTokens: 15, finalReportReserveTokens: 9 } }),
    await run({ runtimeLimits: { repeatToolLimit: 2, repeatToolWarningAt: 1 } }),
    await run({ ledgerLimits: { maxModelCalls: 1 } }),
    await run({ ledgerLimits: { maxToolCalls: 1 } }),
    await run({ ledgerLimits: { maxSerializedBytes: 1 } }),
    await run({}, 8, "step"),
    await run({ runtimeLimits: { toolCycleWarningAt: 1, toolCycleLimit: 2 } }, 8, "cycle"),
    await run({ runtimeLimits: { maxConsecutiveToolErrors: 2, consecutiveToolErrorWarningAt: 1 } }, 8, "failed"),
  ]
  for (const onExhausted of ["stop", "force-final-answer", "continue"]) {
    outcomes.push(await run({ runtimeLimits: { onExhausted } }, 1))
  }
  return outcomes
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "run_limits.json"), "utf8"))
it("enforces each ledger and loop guard at the same request as the reference", async () => {
  expect(await exercise()).toEqual(expected)
})
