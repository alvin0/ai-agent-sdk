import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { expect, it } from "vitest"
import { defineTool } from "../../../packages/core/src/agent/tool/definition.ts"
import { runAround } from "../../../packages/core/src/internal/rust-host/run-tool-around.ts"
import { toolPolicyPort } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import type { ToolCallContext, ToolInterceptor } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"

it("captures the optional output schema descriptor once at definition", () => {
  let reads = 0
  const tool = defineTool(new Proxy({
    name: "read", description: "Read", parameters: {}, experimentalOutputSchema: { type: "string" },
    execute: () => "value",
  }, {
    getOwnPropertyDescriptor(target, key) {
      if (key === "experimentalOutputSchema") reads++
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  }))
  expect(reads).toBe(1)
  expect(tool.experimentalOutputSchema).toEqual({ type: "string" })
})

it("assimilates an around callback's thenable with one getter read and its original receiver", async () => {
  const trace: string[] = []
  const result = { isError: false, value: 1, content: [] }
  const thenable = {
    get then() {
      trace.push("then")
      return function (this: unknown, resolve: (value: typeof result) => void) {
        trace.push(this === thenable ? "bound" : "unbound")
        resolve(result)
      }
    },
  }
  const unexpected = (): never => { throw new Error("unexpected body or failure") }
  const policies = [{ around: () => thenable } as unknown as ToolInterceptor]
  const answer = await runAround([0], {} as ToolCallContext, policies, [], unexpected, unexpected)
  expect(answer).toEqual({ kind: "returned", result })
  expect(trace).toEqual(["then", "bound"])
})

it("matches the permission result reads in 65bdc1d ToolAuthorization.approve", async () => {
  for (const decision of ["deny", "abort", "allow", undefined] as const) {
    const trace: string[] = []
    const answer = {
      get decision() { trace.push("decision"); return decision },
      get reason() { trace.push("reason"); return "because" },
      get by() { trace.push("by"); return "hook" as const },
      get updatedArgs() { trace.push("updatedArgs"); return decision === "allow" ? {} : undefined },
      get unused(): never { throw new Error("unexpected read") },
    }
    const port = toolPolicyPort([{ permission: async () => answer } as unknown as ToolInterceptor], {
      context: () => ({} as ToolCallContext),
      replace() { trace.push("replace"); return 5 },
      fault(cause) { throw cause }, getError() { throw new Error("unexpected error") },
    })
    const reply = await port.perform([{ kind: "permission", args: 0, policy: 0 }])
    expect(reply).toMatchObject([{ kind: "permission" }])
    // The decision counts after the review of replaced arguments.
    if (decision === "allow") {
      expect(reply).toMatchObject([{ answer: { updatedArgs: 5, deferred: true } }])
      expect(await port.perform([{ kind: "confirmPermission" }]))
        .toMatchObject([{ kind: "permission", answer: { decision: "allow" } }])
    }
    if (decision === "deny") {
      expect(trace).toEqual(["decision", "reason", "by"])
    } else if (decision === "abort") {
      expect(trace).toEqual(["decision", "decision", "reason"])
    } else {
      const replacement = decision ? ["updatedArgs", "replace"] : []
      expect(trace).toEqual(["decision", "decision", "updatedArgs", ...replacement, "decision"])
    }
  }
})

import { vi } from "vitest"
import { toolFaultSink } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import * as decisions from "../../../packages/core/src/internal/rust-host/tool-interceptor-decisions.ts"
import { programState } from "../../../packages/core/src/internal/rust-host/run-program-host.ts"
import { programToolFacts } from "../../../packages/core/src/internal/rust-host/run-program-capabilities.ts"
import { captureSessionOptions } from "../../../packages/core/src/internal/rust-host/run-engine.ts"
import type { PolicyEffect } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"

it("posts the original error when materializing the broker answer throws", async () => {
  const error = new Error("bad answer")
  const spy = vi.spyOn(decisions, "brokerReceipt").mockImplementationOnce(() => { throw error })
  const errors: unknown[] = []
  const port = toolPolicyPort([], {
    context: () => ({} as ToolCallContext), replace: () => 0,
    approve: () => ({ request: {} as never, pending: Promise.resolve("allow" as const) }),
    fault: toolFaultSink(errors), getError: id => errors[id],
  })
  try {
    expect(await port.perform([{ kind: "broker", args: 0 }])).toMatchObject([{ kind: "brokerStarted" }])
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(await port.perform([{ kind: "awaitBroker" }])).toMatchObject([
      { kind: "failure", error: 0, failure: { code: "TOOL_FAILED", message: "bad answer" } },
    ])
    expect(errors[0]).toBe(error)
  } finally { spy.mockRestore() }
})

it("rejects a mixed hook wave before starting any callback", () => {
  const port = toolPolicyPort([], {} as never)
  for (const kind of ["hook", "parseHook"]) {
    expect(() => port.perform([{ kind: "awaitBroker" }, { kind }] as PolicyEffect[])).toThrow(TypeError)
  }
})

it.each([true, false])("relays the initial program abort without AbortSignal.any (pre-aborted %s)", pre => {
  const original = Object.getOwnPropertyDescriptor(AbortSignal, "any")
  const reason = new Error("initial")
  const parent = new AbortController()
  if (pre) parent.abort(reason)
  Object.defineProperty(AbortSignal, "any", { configurable: true, value: undefined })
  const abort = vi.spyOn(AbortController.prototype, "abort")
  try {
    const close = toolFlow<(reason: unknown) => void>("attach",
      programState({} as never, {} as never), { kind: "open", id: 0, descriptors: [] },
      { tools: [], signal: parent.signal, errors: [] })
    if (!pre) parent.abort(reason)
    const child = abort.mock.contexts.find(controller => controller !== parent)
    expect((child as AbortController)?.signal.reason).toBe(reason)
    close(reason)
  } finally {
    abort.mockRestore()
    if (original) Object.defineProperty(AbortSignal, "any", original)
    else Reflect.deleteProperty(AbortSignal, "any")
  }
})

it("looks up prototype methods at each call and keeps their receiver", async () => {
  const trace: unknown[] = []
  class Interceptor {
    name = "bound"
    get permission() {
      trace.push("get")
      return async function (this: unknown) { trace.push(this); return {} }
    }
  }
  const source = new Interceptor()
  const item = captureSessionOptions({ registry: {} as never, interceptors: [source] }).interceptors![0]!
  for (let i = 0; i < 2; ++i) await item.permission!({} as ToolCallContext)
  expect(trace).toHaveLength(4)
  expect(trace[0]).toBe("get")
  expect(trace[1]).toBe(source)
  expect(trace[2]).toBe("get")
  expect(trace[3]).toBe(source)
})

it("captures tool facts once per run and observes replacement identities", () => {
  const rows = new WeakMap()
  let reads = 0
  const tool = { name: "reader", get description() { return String(++reads) }, parameters: {}, execute: () => "ok" }
  const read = (input: typeof tool) => programToolFacts([input], () => 1, rows)[0]!.description
  expect(read(tool)).toBe("1")
  expect(read(tool)).toBe("1")
  expect(read({ ...tool })).toBe("2")
})

import { runProgramPort } from "../../../packages/core/src/internal/rust-host/run-program-port.ts"

it("keeps the generation lookup after a failed load until Rust confirms release", () => {
  const retained = new Map([["h", "source"]])
  const lookups: string[] = []
  let retry = false
  const port = runProgramPort({
    loadProgramResult: () => JSON.stringify(retry ? { ok: true, value: 1 } : { ok: false, code: "unavailable" }),
    releaseProgramResult: () => true,
  } as unknown as Parameters<typeof runProgramPort>[0], { id: 0 as never, descriptors: [] }, {
    state: { ended: undefined, execution: new AbortController().signal },
    retained, observe() {}, sourceGeneration(name: string) { lookups.push(name); return { tool: 1, generation: 2 } },
  } as unknown as Parameters<typeof runProgramPort>[2])
  expect(port.load("h").ok).toBe(false)
  retry = true
  expect(port.load("h").ok).toBe(true)
  expect(lookups).toEqual(["source", "source"])
  expect(port.release("h")).toBe(true)
  expect(retained.has("h")).toBe(false)
})

import { dispatchToolCall } from "../../../packages/core/src/agent/tool/pipeline.ts"
import { ToolRegistry } from "../../../packages/core/src/agent/tool/registry.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/brand.ts"

it("retains the original interceptor receiver and method across an asynchronous dispatch", async () => {
  const catalog = new ToolRegistry()
  catalog.register(defineTool({ name: "read", description: "Read", parameters: {}, execute: () => 42 }))
  const events: string[] = []
  let replaced = false
  const original = {
    name: "policy",
    get around(): NonNullable<ToolInterceptor["around"]> {
      events.push("get")
      if (replaced) throw new Error("live read")
      return async function (this: unknown, _context, next) {
        events.push(this === original ? "bound" : "wrong")
        return next()
      }
    },
  }
  const pending = dispatchToolCall({
    catalog, signal: new AbortController().signal, position: { turn: 1, step: 1 },
    call: { callId: ToolCallId("call"), toolName: "read", rawArguments: "{}" },
    get interceptors() { events.push("list"); return [original] },
  })
  replaced = true
  expect((await pending).isError).toBe(false)
  expect(events).toEqual(["list", "get", "bound"])
})

it("keeps invalid method and descriptor observations distinct from omitted options", () => {
  const definition = { name: "read", description: "Read", parameters: {}, execute: () => 42 }
  for (const change of [{ execute: undefined }, { parse: false }, { timeoutMs: true }, { awaitsPerson: false }]) {
    expect(() => defineTool({ ...definition, ...change } as never)).toThrow("tool definition is invalid")
  }
  const source = Object.defineProperty({ ...definition }, "completionExempt", {
    get() { throw new Error("accessor invoked") },
  })
  expect(() => defineTool(source)).toThrow("tool definition is invalid")
})

it("keeps catalog reads in order and never caches failed generations", () => {
  const reads: string[] = []
  const tool = {
    get name() { reads.push("name"); return "lookup" },
    get experimentalProgramContext() { reads.push("context"); return () => "context" },
    get description() { reads.push("description"); return "Find" },
    get parameters() { reads.push("parameters"); return {} },
    get experimentalOutputSchema() { reads.push("schema"); return {} },
    execute: () => 1,
  }
  const rows = new WeakMap()
  const failure = new Error("generation")
  expect(() => programToolFacts([tool], () => { throw failure }, rows)).toThrow(failure)
  expect(rows.has(tool)).toBe(false)
  const pair = programToolFacts([tool, tool], () => { reads.push("generation"); return 7 }, rows)
  expect(pair[1]).toBe(pair[0])
  expect(reads).toEqual(["name", "name", "generation", "context", "description", "parameters", "schema"])
})
