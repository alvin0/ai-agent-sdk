import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import type { GenerateOptions, ModelCallReport } from "@alvin0/ai-agent-sdk-core"
import { direct } from "./upgrade-direct-fixture"
import { answer, batch, fail } from "./upgrade-fixture"

function instrument(mode: string, log: unknown[], previous?: ModelCallReport) {
  return {
    usageStop: previous && { usageRequired: mode === "prior",
      usageUnavailable: mode === "priorUnavailable", report: previous },
    runId: "run", traceId: "1".repeat(32), modelInvocation: {},
    startOperation(kind: string, input: { data?: { name?: string } }) {
      const id = input.data?.name ?? kind
      log.push(["start", id])
      return id
    },
    endOperation(id: string, status: string, input?: { error?: unknown }) {
      if (id === "onTurnEnd" && input?.error !== undefined) log.push("hook error")
      log.push(["end", id, status])
    },
    async recordModelCall(report: ModelCallReport, request: GenerateOptions) {
      await Promise.resolve()
      log.push(["record", report.status, request.provider, request.model, request.messages.length])
      return { report, usageRequired: mode === "require", usageUnavailable: mode === "unavailable" }
    },
    recordError() { log.push("error") },
    async finalize() { log.push("finalize") },
  }
}

async function firstCall() {
  let prior: ModelCallReport | undefined
  const accounting = instrument("seed", [])
  const record = accounting.recordModelCall
  accounting.recordModelCall = (report, request) => {
    prior = report
    return record(report, request)
  }
  await direct("runTurn", [answer()]).run({ accounting })
  expect(prior).toBeDefined()
  return prior
}

async function exercise(mode: string) {
  const log: unknown[] = []
  const input = mode === "failure" ? fail() : batch()
  const run = direct("runTurn", [input, answer("done")])
  const prompt = mode === "approval" ? {
    interceptors: [{ name: "check", before() { return { kind: "ask", reason: "check" } } }],
    approvals: { async request() { log.push("approve"); return "allow" } },
  } : {}
  const seed = mode.startsWith("prior") ? await firstCall() : undefined
  const outcome = await run.run({ ...prompt, accounting: instrument(mode, log, seed),
    hooks: {
      beforeStep() { log.push("step") },
      afterToolBatch() { log.push("batch") },
      checkpoint() { log.push("checkpoint") },
      beforeCompletion() { log.push("completion") },
      onTurnEnd() { log.push("end") },
    } })
  const { reason } = outcome as unknown as { reason: { kind: string; failure?: { code: string } } }
  return { mode, log, reason: reason.kind, code: reason.failure?.code }
}

it("settles the accounting port between the checkpoint and the decision to dispatch", async () => {
  const rows = []
  for (const mode of ["normal", "require", "unavailable", "failure", "prior", "priorUnavailable", "approval"]) {
    rows.push(await exercise(mode))
  }
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  expect(rows).toEqual(JSON.parse(readFileSync(join(dirname(parity), "bill_port.json"), "utf8")))
})
