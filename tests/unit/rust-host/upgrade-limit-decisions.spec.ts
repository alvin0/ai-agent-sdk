import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createCodeModeTool } from "@alvin0/ai-agent-sdk-code-mode"
import {
  defineAgent, ModelAdapter, ModelRegistry, type GenerateOptions, type ModelInvocationContext, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { defineTool, History } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, batch, call, fail, fixture, round, say, settle, sleep } from "./upgrade-fixture"

const runtimeLimits = { maxTotalTokens: 1000, finalReportReserveTokens: 0 }
const past = "context to keep ".repeat(500)
const policy = (auto: boolean) => ({
  auto, retainTokens: 10, maxInputTokens: 500, compactionRetries: 0,
  summarizationProvider: "p", summarizationModel: "summary",
})

type Fixture = Awaited<ReturnType<typeof fixture>>
async function end(f: Fixture) {
  const result = await settle(f.run("now"))
  let reason: string | undefined
  if ("outcome" in result) reason = result.outcome.reason.kind
  else if ("code" in result) reason = result.code
  else if ("text" in result) reason = result.text
  const errors = result.report?.errors.map(error => error.code)
  return { reason, errors, models: f.model.requests.map(r => r.model), budget: result.report?.usage.budgetTokens }
}

function details(f: Fixture) {
  return {
    history: f.session.snapshot().history.entries.map(entry => entry.event.kind),
    ends: f.events.filter(event => event.type === "compaction-end").map(event => (event as { status?: string }).status),
  }
}

async function estimated(terminal: boolean) {
  const estimates: string[] = []
  const usagePolicy = { onMissing: "estimate", estimator: {
    id: "local", estimate() { estimates.push("estimate"); return { outputTokens: 4 } },
  } }
  const first = round(terminal ? [say("done")] : [call()], terminal ? "stop" : "tool-calls", { inputTokens: 3 })
  const f = await fixture({ replies: [first, answer()], session: { runtimeLimits, usagePolicy } })
  return { ...await end(f), estimates }
}

class PartialUsage extends ModelAdapter {
  calls = 0
  constructor(readonly terminal: boolean, readonly extra: boolean) { super() }
  override async *stream(input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    if (++this.calls > 1) { yield* answer(); return }
    context!.declareProviderAttemptAccounting!()
    if (this.extra) {
      const first = await context!.startProviderAttempt!({
        provider: input.provider, model: input.model, method: "POST", origin: "https://example.invalid",
      })
      first.end({ status: "error", dispatchState: "sent" })
    }
    const attempt = await context!.startProviderAttempt!({
      provider: input.provider, model: input.model, method: "POST", origin: "https://example.invalid",
    })
    attempt.end({ status: "success", dispatchState: "sent", reported: { inputTokens: 3 }, usageFinal: false })
    const reply = this.terminal ? answer() : batch()
    yield* reply.filter(chunk => chunk.type !== "usage")
  }
}

async function partial(terminal: boolean, extra = false) {
  const model = new PartialUsage(terminal, extra)
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], model)
  const estimates: string[] = []
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "go", compaction: false,
    tools: [defineTool({ name: "t", description: "t", parameters: { type: "object" }, execute: () => "ok" })] })
  const session = agent.createSession({ registry, runtimeLimits, usagePolicy: { onMissing: "estimate",
    estimator: { id: "local", async estimate() { estimates.push("estimate"); return { outputTokens: 4 } } } } })
  try {
    const run = session.stream("go")
    const reason = await run.result.then(r => r.outcome.reason.kind, (e: { code: string }) => e.code)
    const report = await run.report
    return { reason, estimates, calls: model.calls, coverage: report.modelCalls.map(c => c.coverage),
      budget: report.usage.budgetTokens, errors: report.errors.map(error => error.code) }
  } finally { await session.close() }
}

async function pressure(broken: boolean, onMissing: "warn" | "fail" | "estimate", limited = false) {
  const log: string[] = []
  const usagePolicy = onMissing !== "estimate" ? { onMissing } : { onMissing, estimator: {
    id: "summary", estimate() { log.push("estimate"); return { inputTokens: 1, outputTokens: 1 } },
  } }
  const lifecycleHooks = { PostCompact: [{ handler() { log.push("post"); return {} } }] }
  const f = await fixture({ slow: true, replies: [answer("checkpoint").filter(c => c.type !== "usage"), answer()],
    def: { compaction: { ...policy(true), ...(limited ? { maxSummaryStreamEvents: 2 } : {}) }, tools: [] },
    session: { runtimeLimits, usagePolicy, lifecycleHooks } })
  f.session.inject(past)
  f.model.beforeChunk = chunk => {
    if (broken && f.model.requests.length === 1 && chunk.type === "block-end") throw Error("summary broke")
  }
  return { ...await end(f), log, ...details(f) }
}

async function manual(runtime: boolean, onMissing: "warn" | "fail" | "estimate") {
  let estimates = 0
  const usagePolicy = onMissing !== "estimate" ? { onMissing } : { onMissing, estimator: {
    id: "local", estimate() { estimates++; return { inputTokens: 3, outputTokens: 1 } },
  } }
  const f = await fixture({ runtime, replies: [answer("short").filter(c => c.type !== "usage")],
    def: { compaction: policy(false), tools: [] }, session: { runtimeLimits, usagePolicy } })
  f.session.inject(past)
  f.session.inject("new ".repeat(200))
  let outcome: unknown
  try { outcome = (await f.session.compact())?.summary ?? null }
  catch (error) {
    const e = error as Error & { code?: string }
    outcome = { code: e.code, message: e.message }
  }
  return { outcome, estimates, calls: f.model.requests.length, ...details(f) }
}

async function approval() {
  const log: string[] = []
  const ask = defineTool({ name: "ask", description: "ask", parameters: { type: "object" },
    awaitsPerson: true, timeoutMs: 30, execute() { log.push("execute"); return 1 } })
  const interceptors = [{ name: "ask", before() { return { kind: "ask", reason: "check" } } }]
  const approvals = { async request() { log.push("approve"); await sleep(100); return "allow" } }
  const f = await fixture({ replies: [batch(call("a", "ask")), answer()], def: { tools: [ask] },
    session: { approvals, interceptors } })
  await end(f)
  const input = f.model.requests[1]?.messages.flatMap(m => m.content).find(b => b.type === "tool-result")
  return { log, content: input?.content, failed: input?.isError }
}

async function nested(review = false) {
  const after: string[] = []
  const replies: unknown[] = []
  const pause = defineTool({ name: "pause", description: "pause", parameters: { type: "object" },
    awaitsPerson: true, async execute() { await sleep(650); return "ack" } })
  const code = createCodeModeTool({ executor: { id: "fixture", async execute(_, bridge) {
    const result = await bridge.call("pause", {})
    replies.push(result.ok ? result.value : result.code)
    return { logs: [], result: result.ok }
  } } })
  const f = await fixture({ replies: [batch(call("a", code.name, '{"code":"go"}')), answer()],
    def: { tools: [code, pause] }, session: {
      ...(review ? { interceptors: [{ name: "observe", after(c: { toolName: string }, _: unknown, next: () => unknown) {
        after.push(c.toolName)
        return next()
      } }] } : {}),
      runtimeLimits: { maxToolDurationMs: 400 },
      experimentalPrograms: [{ tool: code.name, allow: ["pause"], maxCalls: 1 }] } })
  return { ...await end(f), replies, ...(review ? { after } : {}) }
}

async function retries() {
  const steps: number[] = []
  const hooks = { onRequestError(c: { step: number }) { steps.push(c.step); return "retry" } }
  const f = await fixture({ replies: [batch(), ...Array.from({ length: 12 }, () => fail(true)), answer()],
    def: { mode: "deep", maxTurns: 1, finalizeSteps: 2 }, session: { hooks } })
  return { ...await end(f), steps }
}

async function overflow() {
  const tokens = { inputTokens: Number.MAX_SAFE_INTEGER - 2, outputTokens: 1 }
  const f = await fixture({ replies: [round([call()], "tool-calls", tokens), answer()] })
  const { report } = await settle(f.run())
  return { authoritative: report.usage.authoritative, errors: report.errors.map(e => e.code) }
}

class Invalid extends ModelAdapter {
  override async *stream(input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    context!.declareProviderAttemptAccounting!()
    const attempt = await context!.startProviderAttempt!({
      provider: input.provider, model: input.model, method: "POST", origin: "https://example.invalid",
    })
    const reported = { inputTokens: -1 }
    attempt.end({ status: "success", dispatchState: "sent", reported })
    yield { type: "usage", usage: reported } as StreamChunk
    yield { type: "finish", reason: { kind: "stop" } }
  }
}

async function invalid() {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Invalid())
  const agent = defineAgent({ id: "a", provider: "p", model: "gpt-6-luna", instructions: "go", compaction: false })
  const session = agent.createSession({ registry })
  try {
    const run = session.stream("go")
    const status = await run.result.then(r => r.outcome.reason.kind, (e: { code: string }) => e.code)
    const report = await run.report
    return { status, coverage: report.modelCalls[0]?.coverage, usage: report.usage.coverage,
      errors: report.errors.map(e => e.code) }
  } finally { await session.close() }
}

async function malformed() {
  const aborted = [{ type: "finish", reason: { kind: "aborted" } }] as StreamChunk[]
  const wideIndex = 2 ** 32
  const wide = answer().map(chunk => "index" in chunk ? { ...chunk, index: wideIndex } : chunk)
  return { aborted: await end(await fixture({ replies: [aborted] })),
    wide: await end(await fixture({ replies: [wide] })) }
}

class ShortHistory extends History {
  clearOnInput = false
  override append(...args: Parameters<History["append"]>) {
    if (this.clearOnInput && args[0].kind === "user") {
      this.clearOnInput = false
      return super.append(args[0], { op: "replace", from: 1, to: this.entries().length })
    }
    return super.append(...args)
  }
}

async function cooldown() {
  const history = new ShortHistory()
  const f = await fixture({ slow: true, session: { history }, def: { tools: [], compaction: policy(true) },
    replies: [answer("summary"), answer(), answer(), answer(), answer(), answer(), answer()] })
  f.model.beforeChunk = chunk => {
    if (f.model.requests.length === 1 && chunk.type === "block-end") throw Error("no summary")
  }
  f.session.inject(past)
  await end(f)
  history.clearOnInput = true
  await end(f)
  f.session.inject(past)
  const counts = []
  for (let i = 0; i < 3; i++) {
    await end(f)
    counts.push(f.model.requests.filter(request => request.model === "summary").length)
  }
  return { counts, length: f.model.requests[2]?.messages.length }
}

async function sample() {
  return {
    partial: [await partial(false), await partial(true), await partial(false, true), await partial(true, true)],
    limited: [await pressure(false, "fail", true), await pressure(false, "warn", true),
      await pressure(false, "estimate", true)],
    estimated: [await estimated(false), await estimated(true)],
    broken: [await pressure(true, "fail"), await pressure(true, "warn"), await pressure(true, "estimate")],
    plain: [await manual(false, "fail"), await manual(false, "estimate")],
    runtime: [await manual(true, "warn"), await manual(true, "fail")],
    refused: [await pressure(false, "fail"), await pressure(false, "warn")],
    approval: await approval(), nested: await nested(), retries: await retries(), malformed: await malformed(),
    staged: await nested(true), overflow: await overflow(), invalid: await invalid(), cooldown: await cooldown(),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("applies estimates, summary admission and human deadlines before another dispatch", async () => {
  const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "limit_decisions.json"), "utf8"))
  expect(await sample()).toEqual(expected)
})
