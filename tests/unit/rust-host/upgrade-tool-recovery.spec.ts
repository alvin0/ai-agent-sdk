import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { batch, call, fixture, tool } from "./upgrade-fixture"

interface Receipt {
  value?: number
  meta?: { duplicateOfCallId?: string }
  error?: { code?: string }
}

interface Case {
  exempt: boolean
  safe: boolean
  same: boolean
  runs: string[]
  results: [number, string | null, string | null][]
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const cases = JSON.parse(readFileSync(join(dirname(parity), "tool_recovery.json"), "utf8")) as Case[]

it.each(cases)("settles repeated calls with %j", async record => {
  const { exempt, safe, same } = record
  const runs: string[] = []
  const f = await fixture({
    slow: true, replies: [batch(), batch(call("b", "t", same ? "{}" : '{"n":1}'))],
    def: { tools: [{ ...tool(id => runs.push(id), "t", safe), budgetExempt: exempt }] },
    session: { runtimeLimits: { repeatToolWarningAt: 2, repeatToolLimit: 2 } },
  })
  await f.run()
  const results = f.events.filter(e => e.type === "tool-result").map(e => {
    const result = e.result as Receipt
    return [result.value ?? null, result.meta?.duplicateOfCallId ?? null, result.error?.code ?? null]
  })
  expect(runs).toEqual(record.runs)
  expect(results).toEqual(record.results)
})
