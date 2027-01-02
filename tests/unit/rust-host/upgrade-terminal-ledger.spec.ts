import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { withoutRunReport, type RunReport, type RuntimeAgentRunEvent } from "@alvin0/ai-agent-sdk-core"
import { answer, batch, fail, fixture } from "./upgrade-fixture"

async function record(name: string) {
  const control = new AbortController()
  const replies = { tool: [batch(), answer()], failure: [fail()] }[name] ?? [answer()]
  const f = await fixture({ control, replies,
    session: name === "limit" ? { runtimeLimits: { maxModelRequestBytes: 1 } } : {} })
  if (name === "cancel") control.abort(new Error("stop"))
  const stream = f.session.stream("hi", { signal: control.signal })
  try { for await (const _ of stream) { /* consume */ } } catch { /* terminal report survives */ }
  return stream.report
}

function terminal(report: RunReport) {
  const base = { schemaVersion: 1, runId: report.runId, traceId: report.traceId, sequence: 1, report }
  const event = report.status === "success"
    ? { ...base, type: "usage", usage: report.usage }
    : { ...base, type: "error", error: report.errors[0] }
  const stripped = withoutRunReport(event as RuntimeAgentRunEvent)
  expect(stripped).not.toHaveProperty("report")
  expect(Object.isFrozen(stripped)).toBe(true)
  expect(stripped).toMatchObject({ type: event.type })
}

function project(report: RunReport) {
  const calls = report.modelCalls.map(call => ({
    ...call, modelCallId: !!call.modelCallId, spanId: !!call.spanId,
    start: !!call.startedAt, end: !!call.endedAt, duration: call.durationMs >= 0,
    startedAt: undefined, endedAt: undefined, durationMs: undefined, firstOutputMs: call.firstOutputMs !== undefined,
    runId: call.runId === report.runId, traceId: call.traceId === report.traceId,
  }))
  return {
    ...report, runId: !!report.runId, traceId: !!report.traceId, startedAt: !!report.startedAt,
    endedAt: !!report.endedAt, durationMs: report.durationMs >= 0, modelCalls: calls,
  }
}

it("retains the full terminal record at the host only", async () => {
  const rows = []
  for (const name of ["success", "failure", "tool", "limit", "cancel"]) {
    const report = await record(name)
    terminal(report)
    rows.push({ name, report: project(report) })
  }
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  expect(rows).toEqual(JSON.parse(readFileSync(join(dirname(parity), "terminal_ledger.json"), "utf8")))
})
