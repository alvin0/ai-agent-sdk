import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { UsageEstimationInput } from "@alvin0/ai-agent-sdk-core/observability"
import { fixture, round, say } from "./upgrade-fixture"

function reply(kind: string) {
  const text = [say("ok")]
  if (kind === "complete") return round(text)
  if (kind === "partial") return round(text, "stop", { inputTokens: 3, cacheReadTokens: 5 })
  return round(text).filter(chunk => chunk.type !== "usage")
}

async function run(kind: string) {
  const calls: object[] = []
  const onMissing = kind === "fail" || kind === "warn" ? kind : "estimate"
  const estimator = {
    id: "local",
    async estimate({ report, runId, modelCallId, model, provider, signal, request }: UsageEstimationInput) {
      calls.push({ requestAbort: request.signal?.aborted ?? "absent", model, provider,
        aborted: signal.aborted, coverage: report.coverage, reported: report.reported,
        request: request.model, ids: runId === report.runId && modelCallId === report.modelCallId })
      if (kind === "throw") throw new Error("broken")
      if (kind === "timeout") await new Promise(resolve => signal.addEventListener("abort", resolve, { once: true }))
      if (kind === "empty") return {}
      return { inputTokens: 8, outputTokens: 4, cacheReadTokens: 7, reasoningTokens: 2 }
    },
  }
  const usagePolicy = { onMissing, estimator, estimateTimeoutMs: kind === "timeout" ? 20 : 5000 }
  const task = await fixture({ replies: [reply(kind)], session: { usagePolicy } })
  return task.run().then(response => {
    if (!("outcome" in response)) throw Error("expected standalone agent")
    const { report, outcome } = response
    const { reported, estimated, authoritative, budgetTokens } = report.usage
    const failure = outcome.reason.kind === "error" ? { failure: outcome.reason.failure } : {}
    return { kind, calls, reported, estimated: estimated ?? null, authoritative,
      budgetTokens: budgetTokens ?? null, ...failure }
  }, (error: Error) => ({ kind, calls, error: error.message }))
}

async function exercise() {
  const rows = []
  for (const kind of ["warn", "fail", "complete", "missing", "partial", "empty", "throw", "timeout"]) {
    rows.push(await run(kind))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "usage_estimation.json"), "utf8"))
it("keeps estimates separate from provider counters and enforces missing usage policy", async () => {
  expect(await exercise()).toEqual(expected)
})
