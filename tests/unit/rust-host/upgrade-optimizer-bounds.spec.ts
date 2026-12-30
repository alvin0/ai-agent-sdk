import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createContextOptimizer } from "@alvin0/ai-agent-sdk-core/memory"
import { createMemorySpillStore } from "@alvin0/ai-agent-sdk-core/tools"

function check(work: () => void) {
  try {
    work()
    return null
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return error.message
  }
}

function exercise() {
  const store = createMemorySpillStore()
  const optionCases = [
    {}, { summaryBytes: 256 }, { summaryBytes: 255 }, { observationThresholdBytes: 0 },
    { fullRequests: 0 }, { maxObservations: 0 }, { maxMilestones: 0 }, { reductionThresholdBytes: 0 },
  ]
  const options = optionCases.map(item => check(() => createContextOptimizer({ store, ...item }).dispose()))
  const milestone = { id: "a", summary: "fine", throughSeq: 1, remainingTurns: 1, compactionCost: 0 }
  const changes = [
    {}, { id: "🌏".repeat(32) }, { summary: "🌏".repeat(2048) }, { id: "🌏".repeat(33) },
    { summary: "🌏".repeat(2049) }, { id: "\uFEFF" }, { summary: "" }, { remainingTurns: 0 },
    { throughSeq: 0 }, { compactionCost: Number.NaN }, { historyTokenCost: Number.POSITIVE_INFINITY },
    { historyTokenCost: 0 }, { compactionCost: 0.5, historyTokenCost: 0.01 },
  ]
  const milestones = changes.map(item => check(() => {
    const owner = createContextOptimizer({ store })
    owner.completeMilestone({ ...milestone, ...item })
  }))
  return { options, milestones }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "optimizer_bounds.json"), "utf8"))

it("checks safe limits, byte widths, costs and default optimizer settings", () => {
  expect(exercise()).toEqual(expected)
})
