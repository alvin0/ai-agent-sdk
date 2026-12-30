import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { answer, bare, batch, fail, fixture, settle, tool } from "./upgrade-fixture"
import type { TurnHooks, TurnEndContext } from "@alvin0/ai-agent-sdk-core/agent"

function history({ snapshot }: Pick<TurnEndContext, "snapshot">) {
  return snapshot.entries.map(entry => [entry.seq, entry.event.kind])
}

function wait(signal?: AbortSignal) {
  return new Promise<void>(resolve => {
    if (signal?.aborted) resolve()
    else signal?.addEventListener("abort", () => resolve(), { once: true })
  })
}

function candidate(input: TurnEndContext) {
  const { text, steps, reason, toolCalls, yielded, traceId, usage, usageReport } = input.outcome
  return { text, reason, steps, toolCalls, yielded: yielded === true, usage: usage ?? null,
    traced: traceId.length > 0, canContinue: input.canContinue, snapshot: history(input),
    report: Object.keys(usageReport).sort() }
}

async function notify(input: { emit: Parameters<NonNullable<TurnHooks["beforeStep"]>>[0]["emit"] }, id: string) {
  await input.emit({ type: "compaction-start", compactionId: id, trigger: "manual", estimatedInputTokens: 42 })
  await input.emit({ type: "compaction-end", compactionId: id, trigger: "manual", status: "failed", error: "busy",
    estimatedTokensBefore: 42, estimatedTokensAfter: 42, shadowedSeqs: [] })
}

function hooks(kind: string, log: unknown[]): TurnHooks {
  const callbacks: TurnHooks = {
    onTerminalRecovery(input) {
      log.push(["recover",input.text, input.defaultText, input.evidence])
      if (kind === "recovery-error") throw Error("cannot format")
      return "restored"
    },
    async beforeStep(input) {
      log.push(["step", input.step, input.workStep ?? null, input.phase ?? null, history(input)])
      if (kind === "retry-emit") await notify(input, "step-" + String(input.step))
      if (kind === "step-teardown") await wait()
      if (kind === "step-timeout") await wait(input.signal)
      if (kind === "step-failure") throw Error("step failed")
      if (kind === "coded") throw Object.assign(Error("step blocked"), { code: "CUSTOM" })
      if (kind === "stop") throw Object.assign(Error("stop"), { code: "LIFECYCLE_HOOK_STOP" })
      if (kind === "abort") throw Object.assign(Error("interrupted"), { code: "TOOL_ABORTED" })
      return { kind: "proceed" }
    },
    async checkpoint(input) {
      log.push(["checkpoint", input.kind, history(input)])
      if (kind === "checkpoint-timeout") await wait(input.signal)
      if (kind === input.kind) throw Error("checkpoint failed")
    },
    async onRequestError(input) {
      log.push(["retry", input.failure.code, input.consecutiveFailures, input.retries, history(input)])
      if (kind === "retry-emit") await notify(input, "retry")
      if (kind === "retry-error") throw Error("retry failed")
      if (kind === "retry-timeout") await wait(input.signal)
      return kind === "retry" || kind === "retry-emit" ? "retry" : "fail"
    },
    async afterToolBatch(calls, signal) {
      log.push(["batch", calls.map(c => [c.toolName, c.toolCallId, c.isError])])
      if (kind === "batch-timeout") await wait(signal)
      if (kind === "batch-failure") throw Error("batch failed")
    },
    async beforeCompletion(input) {
      log.push(["before", candidate(input)])
      if (kind === "complete-timeout") await wait(input.signal)
      if (kind === "complete-failure") throw Error("review failed")
    },
    async onTurnEnd(input) {
      log.push(["end", candidate(input)])
      if (kind === "end-timeout") await wait(input.signal)
      if (kind === "end-failure") throw Error("end failed")
    },
  }
  return callbacks
}

function describeResult(result: Awaited<ReturnType<typeof settle>>) {
  if (!("text" in result)) return { code: result.code ?? null, message: result.message }
  const { reason } = bare(result).outcome
  if (reason.kind === "error") return { code: reason.failure.code, message: reason.failure.message }
  return { text: result.text }
}

async function run(scenario: string) {
  const kind = scenario.replace(/^plain-/, "")
  const log: unknown[] = []
  const first = kind.startsWith("retry") ? fail(true) : batch()
  const stream = [first, kind.startsWith("recovery") ? fail(true) : answer("done")]
  const { onTerminalRecovery, ...plain } = hooks(kind, log)
  const registered = scenario.startsWith("plain-") ? plain : { ...plain, onTerminalRecovery }
  const f = await fixture({
    event(e) {
      if (e.type === "compaction-start" || e.type === "compaction-end") {
        log.push([e.type, "compactionId" in e ? e.compactionId : null])
      }
    },
    def: { tools: [tool(() => { log.push("body"); return 7 })] }, replies: stream,
    session: { hooks: registered, runtimeLimits: { hookTimeoutMs: 50, hookTeardownTimeoutMs: 500 } },
  })
  const result = await settle(f.run())
  const outcome = describeResult(result)
  return { kind: scenario, log, requests: f.model.requests.length, status: result.report.status, outcome }
}

async function exercise() {
  const cases = []
  for (const kind of ["success", "plain-step-failure", "plain-retry-timeout", "plain-before-model-request",
    "recovery", "recovery-error", "retry-emit", "step-teardown", "retry", "retry-error", "retry-timeout",
    "before-model-request",
    "before-tool-dispatch", "coded", "abort", "stop", "step-failure", "step-timeout", "checkpoint-timeout",
    "batch-failure", "batch-timeout",
    "complete-failure", "complete-timeout", "end-failure", "end-timeout"]) cases.push(await run(kind))
  return cases
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "turn_hook_controls.json"), "utf8"))
it("matches step, terminal, retry and checkpoint snapshots and failures", async () => {
  expect(await exercise()).toEqual(expected)
})
