import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { fixture, round, say } from "./upgrade-fixture"

async function exercise() {
  const usage = { inputTokens: 3, outputTokens: 2, cacheReadTokens: 7, cacheWriteTokens: 0,
    reasoningTokens: 1, totalTokens: 31 }
  const task = await fixture({ replies: [round([say("reply")], "stop", usage)] })
  const answer = await task.run()
  if (!("outcome" in answer)) throw Error("expected agent outcome")
  expect(answer.outcome.traceId).toMatch(/^[a-f0-9]{32}$/u)
  expect(answer.outcome.traceId).not.toBe(answer.report.traceId)
  return { ...answer.outcome, traceId: "trace" }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected = join(dirname(parity), "usage_outcome.json")
it("retains the public outcome including coverage and trace identity", async () => {
  expect(await exercise()).toEqual(JSON.parse(readFileSync(expected, "utf8")))
})
