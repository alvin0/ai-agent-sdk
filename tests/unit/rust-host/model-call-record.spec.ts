import { describe, expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { defineAgent } from "../../../packages/core/src/agent/index.ts"
import type { ModelInvocationContext } from "../../../packages/core/src/observation/index.ts"
import type { Options } from "./callback-fixture.ts"

const usage = { inputTokens: 5, outputTokens: 2, totalTokens: 7 }
const refused = { status: "error", dispatchState: "not-sent", error: {
  type: "KeyError", message: "secret key text", code: "NO_KEY",
} } as const
const answered = { status: "success", dispatchState: "sent", reported: usage, usageFinal: true } as const
type Terminal = typeof refused | typeof answered
type Plan = {
  terminals?: Terminal[]; declares?: boolean; spends?: boolean; fails?: boolean; spreads?: boolean
  end?: StreamChunk[]
}
const stop: StreamChunk = { type: "finish", reason: { kind: "stop" } }

// An application often puts its own adapter around the one of a provider.
// That adapter records its attempts in the context which it receives.
class Wrapper extends ModelAdapter {
  calls = 0
  constructor(readonly plan: Plan = {}) { super() }

  override async *stream(_input: GenerateOptions, received?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    this.calls++
    const { spends, fails, spreads, end = [stop] } = this.plan
    await this.record(spreads ? { ...received } : received)
    if (fails) throw Object.assign(new Error("secret provider text"), { code: "BROKEN" })
    yield { type: "text-delta", index: 0, text: "ok" }
    if (spends) yield { type: "usage", usage }
    yield* end
  }

  private async record(context?: ModelInvocationContext) {
    const { terminals = [], declares } = this.plan
    if (declares) context?.declareProviderAttemptAccounting?.()
    for (const terminal of terminals) {
      const attempt = await context?.startProviderAttempt?.({
        provider: "offline", model: "gpt-6-luna", method: "POST", origin: "https://offline.invalid",
      })
      attempt?.end(terminal)
    }
  }
}

async function call(adapter: Wrapper, invocation: Options = {}, definition: Options = {}) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], adapter)
  const session = defineAgent({
    id: "calls", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
    ...definition,
  }).createSession({ registry })
  const { outcome, report } = await session.run("Go.", invocation)
  const [record] = report.modelCalls
  return { outcome, report, record }
}

describe("the record of a model call", () => {
  it.each([
    ["an output limit above the window", { maxTokens: 200_000 }, "OUTPUT_TOKEN_LIMIT_EXCEEDED"],
    ["an unknown image policy", { imagePolicy: "ignore" }, "INVALID_IMAGE_POLICY"],
    ["an unknown document policy", { documentPolicy: "ignore" }, "INVALID_DOCUMENT_POLICY"],
  ])("refuses %s before the adapter gets it", async (_name, options, code) => {
    const adapter = new Wrapper()
    const { outcome, report, record } = await call(adapter, options)
    expect(outcome.reason).toMatchObject({ kind: "error", failure: { code } })
    expect(adapter.calls).toBe(0)
    expect(record).toMatchObject({ dispatchState: "not-sent", coverage: "not-applicable", authoritative: true })
    expect(report.usage.authoritative).toBe(true)
    expect(report.errors.map(error => error.code)).not.toContain("USAGE_MISSING")
  })

  it("measures the output limit against the window of the agent", async () => {
    const wide = { contextWindow: 300_000 }
    expect((await call(new Wrapper(), { maxTokens: 250_000 }, wide)).outcome.reason.kind).toBe("completed")
    expect((await call(new Wrapper(), { maxTokens: 300_000 }, wide)).outcome.reason.kind).toBe("error")
  })

  it.each([{}, { spreads: true }])("keeps the attempts that a wrapper records (%j)", async plan => {
    const { outcome, record } = await call(new Wrapper({ ...plan, terminals: [refused, answered], spends: true }))
    expect(record?.attempts.map(attempt => [attempt.attemptNumber, attempt.dispatchState, attempt.coverage]))
      .toEqual([[1, "not-sent", "not-applicable"], [2, "sent", "complete"]])
    expect(record).toMatchObject({ coverage: "complete", reported: usage, authoritative: true })
    expect(outcome.usage).toEqual(usage)
  })

  it("counts the usage of an attempt whose stream breaks", async () => {
    const { outcome, report } = await call(new Wrapper({ terminals: [answered], fails: true }))
    expect(outcome.reason.kind).toBe("error")
    expect(report.usage).toMatchObject({ reported: usage, authoritative: true })
  })

  it.each([
    ["ends its attempt unsent", { terminals: [refused], fails: true }],
    ["starts no attempt", { declares: true, fails: true }],
  ])("misses no usage when the adapter %s", async (_name, plan) => {
    const { report, record } = await call(new Wrapper(plan as Plan))
    expect(record).toMatchObject({ coverage: "not-applicable", possiblyBilledAttemptsWithoutUsage: 0 })
    expect(report.usage).toMatchObject({ reported: {}, authoritative: true })
    expect(report.errors.map(error => error.code)).not.toContain("USAGE_MISSING")
  })

  it("does not know the end of a stream without a finish chunk", async () => {
    const { outcome, record } = await call(new Wrapper({ spends: true, end: [] }))
    expect(outcome.reason.kind).toBe("completed")
    expect(record).toMatchObject({ status: "unknown", error: { code: "OPERATION_TERMINAL_MISSING" } })
    expect(record).not.toHaveProperty("finishReason")
  })

  it("is aborted when the run refuses the stream", async () => {
    const { outcome, record } = await call(new Wrapper({ spends: true, end: [stop, stop] }))
    expect(outcome.reason).toMatchObject({ kind: "error", failure: { code: "INVALID_MODEL_STREAM" } })
    expect(record).toMatchObject({ status: "aborted", finishReason: "stop", reported: usage })
    expect(record).not.toHaveProperty("error")
  })

  it("keeps the text of a provider error out of the report", async () => {
    const { report, record } = await call(new Wrapper({ terminals: [refused], fails: true }))
    expect(record?.error).toMatchObject({ type: "Error", message: "Agent operation failed" })
    expect(record?.attempts[0]?.error).toEqual({ type: "Error", message: "Agent operation failed", code: "NO_KEY" })
    expect(JSON.stringify(report)).not.toContain("secret key text")
    expect(JSON.stringify(report)).not.toContain("secret provider text")
  })
})
