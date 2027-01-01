import { expect, it } from "vitest"
import { resolveProgramContexts } from "../../../packages/core/src/internal/rust-host/run-program-contexts.ts"
import { turnAccounting } from "../../../packages/core/src/internal/rust-host/run-turn-accounting.ts"
import { resolveContextSection } from "../../../packages/core/src/internal/rust-host/run-context-section.ts"
import { estimateUsage } from "../../../packages/core/src/internal/rust-host/run-usage-estimator.ts"
import {
  ownedMemoryStore, performMemoryStore,
} from "../../../packages/core/src/internal/rust-host/run-memory-store-effect.ts"
import { effectCapabilities } from "../../../packages/core/src/internal/rust-host/run-effect-capabilities.ts"
import { runObservationEffects } from "../../../packages/core/src/internal/rust-host/run-observation-effects.ts"
import { runUserInputEffect } from "../../../packages/core/src/internal/rust-host/run-user-input-effect.ts"
import { runWorkClock } from "../../../packages/core/src/internal/rust-host/run-work-clock.ts"
import { snapshotHooks } from "../../../packages/core/src/internal/rust-host/run-turn-snapshot.ts"

function traced<T extends object>(log: string[], value: T) {
  return new Proxy(value, {
    get(target, key, receiver) {
      if (typeof key === "string") log.push(key)
      return Reflect.get(target, key, receiver)
    },
  })
}
const signal = new AbortController().signal
const current = { revision: "old", text: "old text" }
const set = { kind: "set", state: { text: "published", revision: "final" } }
const unchanged = { kind: "unchanged" }
const cases = [
  ["retract", null, [], [], "", { kind: "retract" }],
  ["bad revision", current, [1], [], "r", unchanged],
  ["bad text", current, ["a"], [1], "rt", unchanged],
  ["same revision", current, ["a", "old"], ["x"], "rtr", unchanged],
  ["same text", current, ["a", "b", "final"], ["x", "old text"], "rtrtr",
    { kind: "set", state: { revision: "final", text: "old text" } }],
  ["oversize", current, ["a", "b"], ["x", "y", "🌿"], "rtrtt", unchanged],
  ["new", null, ["a", "final"], ["x", "ok", "published"], "rtttr", set],
  ["replace", current, ["a", "b", "final"], ["x", "y", "ok", "published"], "rtrtttr", set],
] as const

for (const [name, prior, revisions, texts, order, expected] of cases) {
  it.each([false, true])(`preserves live section reads for ${name} (async %s)`, async promised => {
    let reads = ""
    let r = 0, t = 0
    const state = name === "retract" ? undefined : {
      get revision() { reads += "r"; return revisions[r++] },
      get text() { reads += "t"; return texts[t++] },
    }
    const resolve = () => promised ? Promise.resolve(state) : state
    const result = await resolveContextSection([{ resolve }] as never, undefined, {
      current: prior, step: 1, section: 0, touches: [], maxTextBytes: 3,
    }, signal)
    expect(reads).toBe(order)
    expect(result).toStrictEqual(expected)
  })
}

it("stops at a thrown publication getter and retains the previous section", () => {
  const reads: string[] = []
  const resolve = () => traced(reads, {
    get revision() { if (reads.length > 3) throw Error("stale"); return "one" }, text: "x",
  })
  expect(resolveContextSection([{ resolve }] as never, undefined, {
    current: null, step: 1, section: 0, touches: [], maxTextBytes: 3,
  }, signal)).toEqual(unchanged)
  expect(reads).toEqual(["then", "revision", "text", "text", "text", "revision"])
})

it("reads the estimator counters in order and stops on the first invalid counter", async () => {
  for (const inputTokens of [1, NaN]) {
    const log: string[] = []
    const estimate = () => traced(log, { inputTokens })
    const receipt = await estimateUsage({ id: "test", estimate }, {
      report: { modelCallId: "a" }, milliseconds: 100,
    } as Parameters<typeof estimateUsage>[1], {} as never, signal)
    expect(log).toEqual(inputTokens === 1
      ? ["inputTokens", "outputTokens", "totalTokens", "cacheReadTokens", "cacheWriteTokens", "reasoningTokens"]
      : ["inputTokens"])
    expect(receipt.estimate.kind).toBe(inputTokens === 1 ? "counters" : "failed")
  }
})

it("reads the captured store descriptor in order and never executes commit accessors", async () => {
  const log: string[] = []
  const binding = traced(log, { scope: traced(log, { kind: "fixed", key: "a" }), store: {} })
  ownedMemoryStore({ ownedMemoryStore: traced(log, { binding, timeoutMs: 100 }) } as never)
  expect(log).toEqual(["binding", "timeoutMs", "scope", "kind", "scope", "key", "bindingId", "requirement", "store"])
  log.length = 0
  const store = { commit() { return { get revision() { log.push("revision"); return "r" } } } }
  const reply = await performMemoryStore({ id: 1, action: "commit", key: "a", input: { snapshot: {} } } as never,
    store as never, signal, {} as never)
  expect(reply.result.status).toBe("failed")
  expect(log).toEqual([])
})

it("looks up the checkpoint hook before projecting the tool call and reads the error message", async () => {
  const log: string[] = []
  const error = Object.defineProperty(new Error(), "message", { get() { log.push("message"); return "denied" } })
  const hooks = traced(log, { checkpoint() { log.push("called"); throw error } })
  const host = effectCapabilities({ direct: { hooks }, timers: new Map(), signal, loggerContext: () => ({}),
    forget() { log.push("forget") } } as never)
  const reply = await host.perform({ kind: "checkpointTool", id: 2, slot: 3, args: 4, call: {} } as never,
    { snapshot: {} as never })
  expect(reply).toEqual({ kind: "toolCheckpoint", id: 2, failure: "denied",
    diagnostic: { type: "Error", message: "denied" } })
  // The diagnostic of the span reads the message again.
  expect(log.filter((key, i) => key !== log[i - 1])).toEqual(["checkpoint", "called", "forget", "message"])
})

it("captures requestId before dispatch and leaves the broker response opaque", async () => {
  const log: string[] = []
  const response = traced(log, { value: "answer" })
  const broker = traced(log, { request: async () => response })
  const receipt = await runUserInputEffect(broker as never, traced(log, { requestId: "id" }) as never,
    undefined, signal)
  // One read for the promise of the broker, one for the promise that observes its rejection.
  expect(log).toEqual(["requestId", "request", "then", "then"])
  expect(receipt.kind === "answered" && receipt.response).toBe(response)
})

it("reads the span fields before validating even an invalid correlation", async () => {
  const log: string[] = []
  const correlation = traced(log, { traceId: 1 })
  const span = traced(log, { correlation, traceparent: "parent", end() {} })
  const host = runObservationEffects(traced(log, { openSpan: () => span }) as never)
  const replies = await host.dispatch([{ kind: "open", handle: 1, input: {} }] as never)
  expect(log).toEqual(["openSpan", "correlation", "traceparent", "end", "traceId", "spanId", "parentSpanId",
    "runId", "conversationId", "sessionId", "turnId", "modelCallId", "attemptId", "toolCallId", "providerRequestId"])
  expect(replies[0]?.kind).toBe("span-failed")
})

it("checks then invokes the live observation checkpoint before projecting the receipt", async () => {
  const log: string[] = []
  const port = traced(log, { checkpoint: () => traced(log, { eventId: "a" }) })
  await runObservationEffects(port as never).dispatch([
    { kind: "capture", checkpoint: true, event: { eventId: "a" } },
  ] as never)
  expect(log).toEqual(["checkpoint", "checkpoint", "then", "eventId", "status", "durable", "boundary", "reason"])
})

it("does not inspect a synchronous work result for a then getter", () => {
  const log: string[] = []
  const value = traced(log, { then: undefined })
  const clock = runWorkClock()
  const result = clock.measure(1, "tool", () => value)
  expect(log).toEqual([])
  expect(result).toBe(value)
  expect(clock.sample().work?.changes?.map(change => change.kind)).toEqual(["start", "end"])
})

it("snapshots hook references but still looks up beforeStep on the original receiver after capture", () => {
  const log: string[] = []
  const hooks = traced(log, { beforeCompletion: undefined, beforeStep() { log.push("invoke") } })
  const wrapped = snapshotHooks(hooks as never, () => { log.push("snapshot"); return {} as never })
  const reply = wrapped.beforeStep!({} as never)
  expect(log).toEqual(["beforeCompletion", "beforeCompletion", "beforeStep", "snapshot", "beforeStep", "invoke"])
  expect(reply).toEqual({ kind: "proceed" })
})

it("reads model checkpoint once and never shows a cause", async () => {
  const log: string[] = []
  const error = Object.defineProperties(new Error(), {
    message: { get() { log.push("message"); return "model denied" } },
    cause: { get() { log.push("cause") } },
  })
  const hooks = traced(log, { checkpoint() { log.push("called"); throw error } })
  const host = effectCapabilities({ direct: { hooks }, request: {}, signal, loggerContext: () => ({}) } as never)
  const reply = await host.perform({ kind: "checkpointModel", id: 3, messages: [] } as never, { snapshot: {} as never })
  expect(reply).toEqual({ kind: "checkpointModel", id: 3, failure: "model denied",
    diagnostic: { type: "Error", message: "model denied" } })
  expect(log.slice(0, 2)).toEqual(["checkpoint", "called"])
  expect(log.filter(key => key === "checkpoint")).toHaveLength(1)
})

it("captures program renderer references before invoking them", () => {
  const log: string[] = []
  const tool = traced(log, { name: "t", experimentalProgramContext() { log.push("render"); return "v" } })
  expect(resolveProgramContexts([{ name: "t", kind: "render", tools: [] }], [tool] as never))
    .toEqual([{ kind: "set", state: { text: "v", revision: "v" } }])
  expect(log).toEqual(["name", "experimentalProgramContext", "render"])
})

it("reads accounting methods in operation order", () => {
  const log: string[] = []
  const port = traced(log, { recordModelCall() {}, startOperation() { return "a" }, endOperation() {} })
  const ledger = turnAccounting(port as never, "gpt-6-luna")
  ledger.publish({ events: [{ type: "turn-start", turn: 1 }, {
    type: "turn-end", outcome: { reason: { kind: "completed" }, steps: 1, toolCalls: 0 },
  }] } as never)
  expect(log).toEqual(["recordModelCall", "startOperation", "endOperation"])
})
