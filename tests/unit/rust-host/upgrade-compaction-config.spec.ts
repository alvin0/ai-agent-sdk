import { resolveCompactionConfig, type AgentCompactionOptions } from "@alvin0/ai-agent-sdk-core/agent"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"

const cases: readonly (AgentCompactionOptions | undefined)[] = [
  undefined,
  { retainTokens: 0, thresholdRatio: 0.1, auto: false, maxInputTokens: 512,
    compactionRetries: 0, maxOverflowRetries: 0 },
  {
    retainRatio: 0.3, thresholdRatio: 0.7, summarizationModel: " custom ", summarizationProvider: "local",
    summarizationEffort: "medium", maxSummaryTokens: 9, maxSummaryRequestChars: 10, maxSummaryInputChars: 11,
    maxSummaryRequestBytes: 12, maxSummaryResponseBytes: 13, maxSummaryStreamEvents: 14, maxToolResultChars: 15,
    teardownTimeoutMs: 16, summaryTimeoutMs: 17,
  },
  { retainRatio: 0.2, retainTokens: 0 }, { summarizationModel: "only" }, { thresholdRatio: 1 },
  { retainRatio: 0 }, { thresholdRatio: 0.2 }, { maxInputTokens: 0 },
  { summarizationProvider: " ", summarizationModel: "m" }, { summarizationEffort: "" },
  { maxSummaryTokens: 0 }, { maxSummaryRequestChars: 0 }, { maxSummaryInputChars: 0 },
  { maxSummaryRequestBytes: 0 }, { maxSummaryResponseBytes: 0 }, { maxSummaryStreamEvents: 0 },
  { summaryTimeoutMs: 0 }, { teardownTimeoutMs: 0 }, { maxToolResultChars: 0 },
]

function exercise() {
  return cases.map(options => {
    try {
      return resolveCompactionConfig(options)
    } catch (error) {
      if (!(error instanceof Error)) throw error
      return error.message
    }
  })
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("resolves compaction options without constructing a session", () => {
  const reference: unknown = JSON.parse(readFileSync(join(dirname(parity), "compaction_config.json"), "utf8"))
  expect(exercise()).toEqual(reference)
})
