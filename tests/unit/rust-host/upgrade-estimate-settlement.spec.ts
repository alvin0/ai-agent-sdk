import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { UsageEstimationInput } from "@alvin0/ai-agent-sdk-core/observability"
import { answer, fail, fixture, round } from "./upgrade-fixture"

function setup(calls: object[]) {
  return { usagePolicy: { onMissing: "estimate", estimator: {
    id: "local",
    estimate({ request, report, model, provider, signal, runId, modelCallId }: UsageEstimationInput) {
      calls.push({ coverage: report.coverage, status: report.status, reported: report.reported, model, provider,
        linked: Boolean(runId && modelCallId && runId === report.runId && modelCallId === report.modelCallId),
        messages: request.messages.length, matches: model === request.model, interrupted: signal.aborted })
      return { inputTokens: 17, outputTokens: 6 }
    },
  } } }
}

async function settled(partial: boolean, ok = false) {
  const calls: object[] = []
  const chunks = ok ? answer().filter(chunk => chunk.type !== "usage") : fail()
  if (partial) chunks.unshift(...round([], "stop", { inputTokens: 2 }).filter(item => item.type === "usage"))
  const task = await fixture({ session: setup(calls), replies: [chunks] })
  const { report } = await task.run()
  const { reported, estimated, budgetTokens } = report.usage
  return { calls, reported, estimated, budgetTokens }
}

async function maintain(automatic: boolean) {
  const calls: object[] = []
  const summary = answer("short").filter(chunk => chunk.type !== "usage")
  const compaction = { maxInputTokens: automatic ? 1200 : 100000, retainTokens: 10,
    compactionRetries: 0, summarizationProvider: "p", summarizationModel: "summary" }
  const task = await fixture({ session: setup(calls), replies: [answer(), summary, answer()],
    def: { compaction, tools: [] } })
  await task.run("detail ".repeat(800))
  if (automatic) await task.run("keep me")
  else await task.session.compact()
  return { calls, routes: task.model.requests.map(({ model }) => model) }
}

it("attributes estimates to refused calls and maintenance requests", async () => {
  const actual = [await settled(false), await settled(true), await settled(false, true),
    await maintain(false), await maintain(true)]
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const path = join(dirname(parity), "estimate_settlement.json")
  const expected: unknown = JSON.parse(readFileSync(path, "utf8"))
  expect(actual).toEqual(expected)
})
