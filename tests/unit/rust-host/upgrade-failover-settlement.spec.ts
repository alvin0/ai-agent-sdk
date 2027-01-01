import { expect, it, vi } from "vitest"
import {
  ModelAdapter, ModelError, withFailover, withRetry, type GenerateOptions, type StreamChunk,
} from "@alvin0/ai-agent-sdk-core"
import { History, requestRetryHook } from "@alvin0/ai-agent-sdk-core/agent"
import { gate } from "./team-script-fixture"

const policy = { mode: "normal" as const, maxRetries: 1, backoff: { initialDelayMs: 5, jitterRatio: 0 } }
const request = { model: "gpt-6-luna", provider: "pool", messages: [] }

function releaseOnTeardown(controller: AbortController) {
  const timer = globalThis.setTimeout
  const clear = globalThis.clearTimeout
  const closing = new Set<ReturnType<typeof timer>>()
  const settled = gate()
  void settled.passed().then(() => controller.abort(new Error("caller stopped")))
  vi.stubGlobal("setTimeout", (callback: (...args: unknown[]) => void, ms?: number, ...args: unknown[]) => {
    const token = timer(callback, ms, ...args)
    if (ms === 30_000) closing.add(token)
    return token
  })
  vi.stubGlobal("clearTimeout", (token: ReturnType<typeof timer>) => {
    clear(token)
    if (closing.delete(token)) settled.open()
  })
}

function member(trace: string[], finish: boolean) {
  return new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      trace.push(options.provider + (options.signal?.aborted ? " stopped" : ""))
      if (options.provider === "b") {
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      const failure = new ModelError("first attempt", "AUTH")
      if (!finish) throw failure
      yield { type: "finish", reason: { kind: "error", failure: failure.failure } }
    }
  }()
}

async function collect(adapter: ModelAdapter, signal: AbortSignal) {
  const result = []
  for await (const chunk of adapter.stream({ ...request, signal })) {
    if (chunk.type === "finish") result.push(chunk.reason)
  }
  return result
}

it.each([true, false])("cancels after the account settles and before eligibility, error finish %s", async finish => {
  const trace: string[] = []
  const controller = new AbortController()
  const members = ["a", "b"].map(provider => ({ provider, adapter: member(trace, finish) }))
  const adapter = withFailover(members, {
    shouldFailover() { trace.push("eligible"); return true },
    onFailover() { trace.push("switch") },
  })
  releaseOnTeardown(controller)
  try {
    const result = await collect(adapter, controller.signal)
    expect(controller.signal.aborted).toBe(true)
    expect(trace).toEqual(["a"])
    expect(result).toMatchObject([{ kind: "aborted", failure: { code: "AUTH", message: "first attempt" } }])
  } finally {
    vi.unstubAllGlobals()
  }
})

it("keeps the accepted transition when onFailover itself stops the caller", async () => {
  const trace: string[] = []
  const controller = new AbortController()
  const members = ["a", "b"].map(provider => ({ provider, adapter: member(trace, false) }))
  const adapter = withFailover(members, { onFailover() { controller.abort() } })
  expect(await collect(adapter, controller.signal)).toMatchObject([{ kind: "stop" }])
  expect(trace).toEqual(["a", "b stopped"])
})

it("does not repeat the stream when onRetry stops the caller", async () => {
  const trace: string[] = []
  const controller = new AbortController()
  const adapter = withRetry(member(trace, false), {
    policy: { ...policy, retryableCodes: ["AUTH"] }, onRetry() { controller.abort() },
  })
  const result = await collect(adapter, controller.signal)
  expect(trace).toEqual(["pool"])
  expect(result).toMatchObject([{ kind: "aborted", failure: { code: "ABORTED" } }])
})

it.each(["before", "during", "after", "continue"])("requestRetryHook cancellation %s wait", async phase => {
  const controller = new AbortController()
  const started = gate()
  const finished = gate()
  const waits: number[] = []
  const hook = requestRetryHook({ policy, wait(delay) {
    waits.push(delay)
    started.open()
    return finished.passed()
  } })
  if (phase === "before") controller.abort()
  const pending = hook({
    turn: 1, step: 1, signal: controller.signal, snapshot: new History().snapshot(),
    failure: new ModelError("first", "SERVER").failure, retries: 0, consecutiveFailures: 1, async emit() {},
  })
  if (phase !== "before") await started.passed()
  if (phase === "during") controller.abort()
  finished.open()
  if (phase === "after") controller.abort()
  expect(await pending).toBe(phase === "continue" ? "retry" : "fail")
  expect(waits).toEqual(phase === "before" ? [] : [5])
})
