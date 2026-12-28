import { beforeEach, expect, it } from "vitest"
import { sourceDiagnostics } from "./source-diagnostics.ts"
import type { ToolCallContext, ToolInterceptor } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import type { Epoch } from "../../../packages/core/src/internal/rust-host/run-interceptors.ts"
import { beforeInvocation } from "./tool-engine-entry.ts"
import { toolPolicyPort } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import { toolFaultSink } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import { reviewEffects } from "../../../packages/core/src/internal/rust-host/run-tool-after.ts"
import { runAround } from "../../../packages/core/src/internal/rust-host/run-tool-around.ts"

beforeEach(sourceDiagnostics)

const context = { args: {}, signal: new AbortController().signal } as ToolCallContext
function unexpected(): never { throw new Error("unexpected capability") }
const cap = { context: () => context, replace: unexpected, getError: unexpected, fault: unexpected }
const effect = {
  kind: "invoke" as const, policy: 0, epoch: 1 as Epoch, invocation: 1, args: 0, review: false, decides: true,
}

it("awaits an around callback without the live Promise.resolve", async () => {
  const trace: string[] = []
  const descriptor = Object.getOwnPropertyDescriptor(Promise, "resolve")!
  const result = { value: 1, content: [], isError: false }
  const policy = { name: "probe", around() { trace.push("hook"); return result } } as unknown as ToolInterceptor
  let task
  try {
    Object.defineProperty(Promise, "resolve", { configurable: true, get() {
      trace.push("resolve")
      return descriptor.value
    } })
    task = runAround([0], context, [policy], [], unexpected, unexpected)
  } finally {
    Object.defineProperty(Promise, "resolve", descriptor)
  }
  expect(await task).toEqual({ kind: "returned", result })
  expect(trace).toEqual(["hook"])
})

it("reads live Object.assign and Object.hasOwn without swallowing a getter throw", () => {
  const error = new Error("intercepted")
  const policy: ToolInterceptor = { name: "probe", before: unexpected, rewritesArguments: () => true, after: unexpected }
  for (const key of ["assign", "hasOwn"] as const) {
    const original = Object.getOwnPropertyDescriptor(Object, key)!
    let thrown
    try {
      Object.defineProperty(Object, key, { configurable: true, get() { throw error } })
      if (key === "assign") beforeInvocation(policy, cap, effect)
      else {
        const result = { value: 0, content: [], isError: false as const }
        reviewEffects([0], result, context, [policy], unexpected, undefined, unexpected)
      }
    } catch (cause) {
      thrown = cause
    } finally {
      Object.defineProperty(Object, key, original)
    }
    expect(thrown).toBe(error)
  }
})

it("awaits each denial before reading the next handler and preserves its receiver", async () => {
  const trace: string[] = []
  const first = { name: "first", denied: async () => { trace.push("called"); await 0; trace.push("done") } }
  const second = { name: "second", get denied() {
    trace.push("get")
    return async function(this: unknown) { trace.push(this === second ? "bound" : "unbound") }
  } }
  const port = toolPolicyPort([first, second], cap)
  const pending = port.perform([{ kind: "notifyDenial", policies: [0, 1], args: 0, reason: "test", by: "hook" }])
  expect(trace).toEqual(["called"])
  expect(await pending).toEqual([{ kind: "denied" }])
  expect(trace).toEqual(["called", "done", "get", "bound"])
})

it("reads around.call once and reports the original non-callable value", async () => {
  const trace: string[] = []
  let fault: unknown
  const around = { get call() {
    trace.push("call")
    return trace.length === 1 ? 0 : () => trace.push("invoked")
  } }
  await runAround([0], context, [{ name: "probe", around } as unknown as ToolInterceptor], [], cause => {
    fault = cause
    return toolFaultSink([])(cause)
  }, unexpected)
  expect(trace).toEqual(["call"])
  expect(fault).toBeInstanceOf(TypeError)
  expect(String(fault)).toBe("TypeError: hook.call is not a function")
})

it("preserves next and defaultReview names, arities and prototypes", async () => {
  const shapes: unknown[] = []
  const note = (fn: () => unknown) => shapes.push([fn.name, fn.length, Object.hasOwn(fn, "prototype")])
  const result = { value: 1, content: [], isError: false as const }
  const policy = {
    name: "probe",
    before(_call: unknown, next: () => unknown) { note(next); return { kind: "allow" } },
    around(_call: unknown, next: () => unknown) { note(next); return result },
    after(_call: unknown, _input: unknown, next: () => unknown) { note(next); return next() },
  } as unknown as ToolInterceptor
  await toolPolicyPort([policy], cap).perform([effect])
  await runAround([0], context, [policy], [], unexpected, unexpected)
  await reviewEffects([0, 1], result, context, [policy, policy], unexpected, undefined, unexpected)
  expect(shapes).toEqual([["next", 0, false], ["", 0, false], ["", 0, false], ["defaultReview", 0, false]])
})

it("caches the denial iterator next method across awaits", async () => {
  const policies = [0, 0]
  let reads = 0
  const iterator = policies.values()
  Object.defineProperty(policies, Symbol.iterator, { value: () => ({
    get next() { reads++; return iterator.next.bind(iterator) },
  }) })
  const port = toolPolicyPort([{ name: "probe", denied: async () => {} }], cap)
  await port.perform([{ kind: "notifyDenial", policies, args: 0, reason: "test", by: "hook" }])
  expect(reads).toBe(1)
})

it("keeps the packet id, epoch and invocation paired when before reenters synchronously", async () => {
  const port = toolPolicyPort([{ name: "pass", before(_call, next) { return next() } }], cap)
  const first = port.packet({ id: 7, actions: [effect] })
  expect(first).toStrictEqual({
    kind: "toolPolicy", id: 7,
    receipts: [{ kind: "enter", epoch: effect.epoch, invocation: 1, request: 0 }],
  })
  const value = { kind: "allow" as const }
  const second = port.packet({ id: 8, actions: [
    { kind: "resolve", epoch: effect.epoch, request: 0, verdict: { kind: "decision", value } },
  ] })
  expect(second).toBeInstanceOf(Promise)
  // Only the words that change a call reach the engine.
  expect(await second).toStrictEqual({
    kind: "toolPolicy", id: 8,
    receipts: [{ kind: "return", epoch: effect.epoch, invocation: 1, verdict: { kind: "decision", value: {} } }],
  })
})

it("runs the body anew for each next() and hands the outer callback the inner answer", async () => {
  const trace: string[] = []
  const policies = ["outer", "inner"].map(name => ({ name, async around(_call: unknown, next: () => Promise<unknown>) {
    const first = await next() as { value: number }
    if (name === "outer") { trace.push(name + first.value); return first }
    const second = await next() as { value: number }
    trace.push(name + first.value + second.value)
    return second
  } })) as unknown as ToolInterceptor[]
  let runs = 0
  const answer = await runAround([0, 1], context, policies, [], unexpected, () => ({
    kind: "result", result: { facts: 0, value: ++runs, renderedValue: false, additionalContext: [], concludesTurn: false },
  } as never))
  expect(trace).toEqual(["inner12", "outer2"])
  expect(answer).toMatchObject({ kind: "returned", result: { value: 2, isError: false } })
})
