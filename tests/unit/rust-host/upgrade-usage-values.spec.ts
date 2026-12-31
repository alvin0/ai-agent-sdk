import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  addUsageCounters, classifyUsageCoverage, createSpanId, createTraceId, hasUsageCounters,
  possiblyBilledAttemptsWithoutUsage, validateUsageCounters, type AttemptUsageReport, type DispatchState,
  type ModelCallReport, type UsageCounters, type UsageCoverage,
} from "@alvin0/ai-agent-sdk-core"
import {
  authoritativeTokenUsage, budgetTokenTotal, getUsageTotals, summarizeModelCallUsage,
} from "@alvin0/ai-agent-sdk-core/agent"

const zero = { inputTokens: 0, outputTokens: 0 }
const full = {
  inputTokens: 10, outputTokens: 4, totalTokens: 21, cacheReadTokens: 3, cacheWriteTokens: 2, reasoningTokens: 1,
}
const high = { inputTokens: Number.MAX_SAFE_INTEGER, outputTokens: 0 }
const partial = { inputTokens: 8, cacheReadTokens: 2 }
const estimated = { inputTokens: 6, outputTokens: 5 }
const invalid = { inputTokens: -2, outputTokens: 3, totalTokens: 1, reasoningTokens: 4, cacheReadTokens: 0.5 }
const timing = { spanId: createSpanId(), status: "success" as const, durationMs: 1,
  startedAt: "2026-01-01T00:00:00.000Z", endedAt: "2026-01-01T00:00:00.001Z" }

function attempt(dispatchState: DispatchState, coverage: UsageCoverage, reported: UsageCounters): AttemptUsageReport {
  return { ...timing, attemptId: "a", attemptNumber: 1, dispatchState, coverage, reported }
}

function call(
  attempts: AttemptUsageReport[], reported: UsageCounters, estimate?: UsageCounters,
): ModelCallReport {
  const coverage = classifyUsageCoverage(attempts, estimate)
  return {
    ...timing, runId: "run", traceId: createTraceId(), modelCallId: "model", provider: "mock", model: "gpt-6-luna",
    coverage, reported, attempts, authoritative: coverage === "complete",
    ...(estimate ? { estimated: estimate } : {}),
    possiblyBilledAttemptsWithoutUsage: possiblyBilledAttemptsWithoutUsage(attempts),
    delivery: { mode: "operational", requiredBoundary: "none", reachedBoundary: "none", complete: true,
      acceptedCritical: 0, rejectedCritical: 0, pendingCritical: 0 },
  }
}

function summarize(reports: ModelCallReport[]) {
  const summary = summarizeModelCallUsage(reports)
  return { summary, totals: getUsageTotals(summary), authoritative: authoritativeTokenUsage(summary) ?? null,
    budget: budgetTokenTotal(summary) ?? null }
}

function sum(values: UsageCounters[]) {
  try { return { values, result: addUsageCounters(values) } }
  catch (error) { return { values, error: String(error) } }
}

function sample() {
  const missing = attempt("unknown", "missing", {})
  const complete = attempt("sent", "complete", full)
  const unsent = attempt("not-sent", "not-applicable", {})
  const cache = attempt("sent", "partial", partial)
  const success = call([complete], full)
  const retry = call([cache, complete], full)
  const fallback = call([missing], {}, estimated)
  const overflow = call([attempt("sent", "complete", high)], high)
  return {
    validate: [{}, zero, partial, full, invalid, { totalTokens: 0 }, { ...high, outputTokens: 1 },
      { ...estimated, totalTokens: 1 }, { outputTokens: 3, reasoningTokens: 4 },
    ].map(row => ({ row, present: hasUsageCounters(row), raw: validateUsageCounters(row),
      normalized: validateUsageCounters(row, true) })),
    addition: [[], [full, zero], [partial, full], [high, full], [invalid], [estimated, { outputTokens: 7 }]].map(sum),
    classify: [[], [unsent], [complete, unsent], [missing], [unsent, missing], [missing, complete], [cache]]
      .map(rows => ({ plain: classifyUsageCoverage(rows), estimate: classifyUsageCoverage(rows, estimated),
        missing: possiblyBilledAttemptsWithoutUsage(rows) })),
    summary: [[], [success], [retry], [fallback], [call([unsent], {})], [success, fallback], [overflow, success]]
      .map(summarize),
    selection: [success, retry, fallback, call([cache], partial, estimated), call([missing], {})]
      .map(report => budgetTokenTotal(report) ?? null),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("keeps missing usage distinct from zero when validating and combining logical and physical calls", () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "usage_values.json"), "utf8"))
  expect(sample()).toEqual(expected)
})
