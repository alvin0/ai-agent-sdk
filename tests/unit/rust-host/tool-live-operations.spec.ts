import { beforeEach, expect, it } from "vitest"
import { sourceDiagnostics } from "./source-diagnostics.ts"
import type { ToolCallContext, ToolInterceptor } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import type { Epoch } from "../../../packages/core/src/internal/rust-host/run-interceptors.ts"
import { beforeInvocation } from "./tool-engine-entry.ts"
import { toolPolicyPort } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import { toolFaultSink } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import { reviewEffects } from "../../../packages/core/src/internal/rust-host/run-tool-after.ts"
import { runToolAround } from "../../../packages/core/src/internal/rust-host/run-tool-around.ts"

beforeEach(sourceDiagnostics)

const context = { args: {}, signal: new AbortController().signal } as ToolCallContext
function unexpected(): never { throw new Error("unexpected capability") }
const cap = { context: () => context, replace: unexpected, getError: unexpected, fault: unexpected }
const effect = {
  kind: "invoke" as const, policy: 0, epoch: 1 as Epoch, invocation: 1, args: 0, review: false, decides: true,
}

it("looks up Promise.resolve before the around callback and adopts its result once", async () => {
  const trace: string[] = []
  const descriptor = Object.getOwnPropertyDescriptor(Promise, "resolve")!
  const result = { value: 1, content: [], isError: false }
  const policy = {
    name: "probe",
    around() {
      trace.push("hook")
      Object.defineProperty(Promise, "resolve", descriptor)
      return result
    },
  } as unknown as ToolInterceptor
  const port = runToolAround([policy], { ...cap, execute: unexpected, fault: unexpected })
  let task
  try {
    Object.defineProperty(Promise, "resolve", { configurable: true, get() {
      trace.push("resolve")
      return descriptor.value
    } })
    task = port.perform([{ kind: "invoke", policy: 0, invocation: 1, slot: 0, args: 0 }])
  } finally {
    Object.defineProperty(Promise, "resolve", descriptor)
  }
  expect(await task).toMatchObject([{ receipt: { value: { kind: "returned", result } } }])
  expect(trace).toEqual(["resolve", "hook"])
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

it("reads around.call once before context and reports the original non-callable value", async () => {
  const trace: string[] = []
  let fault: unknown
  const around = { get call() {
    trace.push("call")
    return trace.length === 1 ? 0 : () => trace.push("invoked")
  } }
  const port = runToolAround([{ name: "probe", around } as unknown as ToolInterceptor], {
    ...cap, execute: unexpected, context() { trace.push("context"); return context },
    fault(cause) {
      fault = cause
      return toolFaultSink([])(cause)
    },
  })
  await port.perform([{ kind: "invoke", policy: 0, invocation: 1, slot: 0, args: 0 }])
  expect(trace).toEqual(["call", "context"])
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
  const port = runToolAround([policy], { ...cap, execute: unexpected, fault: unexpected })
  await port.perform([{ kind: "invoke", policy: 0, invocation: 1, slot: 0, args: 0 }])
  await reviewEffects([0, 1], result, context, [policy, policy], unexpected, undefined, unexpected)
  expect(shapes).toEqual([["next", 0, false], ["next", 0, true], ["", 0, false], ["defaultReview", 0, false]])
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

it("retains the original around packet across interleaved slots", async () => {
  const result = { value: 42, content: [], isError: false as const }
  const port = runToolAround([{ name: "pass", around(_call, next) { return next() } }], {
    ...cap, execute: unexpected, fault: unexpected,
  })
  const slots = [4, 9]
  const initial = port.perform(slots.map(slot => ({ kind: "invoke", policy: 0, invocation: slot + 10, slot, args: slot })))
  expect(initial).toStrictEqual(slots.map((slot, request) => ({
    slot, receipt: { kind: "next", invocation: slot + 10, request },
  })))
  const replies = await port.perform([1, 0].map(request => ({
    kind: "resolve", slot: slots[request]!, request, value: { kind: "returned", result },
  })))
  expect(replies).toStrictEqual([9, 4].map(slot => ({
    slot, receipt: { kind: "callback", invocation: slot + 10, value: { kind: "returned", result } },
  })))
})
