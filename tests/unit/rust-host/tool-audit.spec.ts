import { expect, it } from "vitest"
import { effectReceipt } from "../../../packages/core/src/internal/rust-host/run-effect-binding.ts"
import { defineTool, type ToolDefinition } from "../../../packages/core/src/agent/tool/definition.ts"
import { ToolRegistry } from "../../../packages/core/src/agent/tool/registry.ts"
import { dispatchToolCall, prepareToolCall, type ToolCallRequest, type ToolInterceptor } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import { snapshotToolSchema } from "../../../packages/core/src/agent/tool/schema-snapshot.ts"
import { beforeInvocation } from "../../../packages/core/src/internal/rust-host/tool-hook-callback.ts"
import { reviewEffects } from "../../../packages/core/src/internal/rust-host/run-tool-after.ts"
import { settleTools } from "../../../packages/core/src/internal/rust-host/run-tool-batch.ts"
import { replacementValue } from "../../../packages/core/src/internal/rust-host/program-handles.ts"
import { concurrency, execute } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import type { Epoch } from "../../../packages/core/src/internal/rust-host/run-interceptors.ts"

const tool = { name: "read", parameters: {}, description: "Read", execute: () => 1 }
const call = { callId: "call" as ToolCallRequest["callId"], toolName: "read", rawArguments: "{}" }
const position = { turn: 1, step: 1 }
const signal = new AbortController().signal
const context = { ...call, ...position, signal, tool, args: {} }
const unexpected = (): never => { throw new Error("unexpected host effect") }
const logger = { child: unexpected, trace: unexpected, debug: unexpected, info: unexpected, warn: unexpected, error: unexpected, fatal: unexpected }

it.each([1, "yes"])("classifies and authorizes truthy rewrite replies (%s) with the same receiver", reply => {
  const catalog = new ToolRegistry()
  catalog.register({ ...tool, isConcurrencySafe: () => true })
  const trace: string[] = []
  const policy = {
    name: "edit",
    rewritesArguments() { trace.push(this === policy ? "rewrite" : "wrong receiver"); return reply },
    before: async () => ({ kind: "allow" }),
  } as unknown as ToolInterceptor
  const prepared = prepareToolCall({
    catalog, signal, position, interceptors: [policy],
    call: {
      get callId() { trace.push("id"); return call.callId },
      get toolName() { trace.push("name"); return call.toolName },
      get rawArguments() { trace.push("raw"); return call.rawArguments },
    },
    get parentCallId() { trace.push("parent"); return call.callId },
    get logger() { trace.push("logger"); return logger },
  })
  expect(prepared.mode).toBe("exclusive")
  const caps = {
    context: () => ({ ...prepared.context, tool: { ...tool, parse() { trace.push("parse"); throw new Error("late") } } }),
    replace() { trace.push("replace"); return 4 }, error: unexpected, getError: unexpected,
  }
  const effect = { kind: "invoke" as const, args: 0, invocation: 1, epoch: 1 as Epoch, policy: 0, review: false }
  expect(() => beforeInvocation(undefined, caps, effect)).toThrow()
  const port = beforeInvocation(prepared.options.interceptors![0], caps, effect)
  port.input.replaceArgs!({})
  expect(port.finish({ kind: "decision", value: { kind: "allow" } })).toMatchObject({ updated: 4 })
  port.input.replaceArgs!({})
  expect(trace.slice(0, 5).sort()).toEqual(["id", "logger", "name", "parent", "raw"])
  expect(trace.slice(5)).toEqual(["rewrite", "rewrite", "replace", "parse"])
})

it("bounds a stuck drain when cancellation arrives after settlement starts", async () => {
  const controller = new AbortController()
  const pending = settleTools(new Set([new Promise<never>(() => {})]), controller.signal, 5)
  await Promise.resolve()
  const cause = new Error("abort")
  controller.abort(cause)
  await expect(pending).rejects.toMatchObject({ code: "TOOL_TEARDOWN_TIMEOUT", cause })
})

it("keeps definition failure causes and rejects false true-only flags", () => {
  const cause = new Error("execute getter")
  expect(() => defineTool({ ...tool, get execute(): never { throw cause } }))
    .toThrow(expect.objectContaining({ code: "INVALID_TOOL", cause }))
  expect(() => defineTool({ ...tool, budgetExempt: false } as unknown as ToolDefinition))
    .toThrow(expect.objectContaining({ code: "INVALID_TOOL" }))
  expect(() => defineTool({ ...tool, parameters: { n: Infinity } }))
    .toThrow(expect.objectContaining({ code: "INVALID_TOOL", cause: expect.any(TypeError) }))
})

it("captures stringify and never exposes an internal schema walk sentinel", () => {
  const limits = { maxNodes: 4, maxDepth: 4, maxObjectFields: 4, maxArrayItems: 4, maxKeyBytes: 4, maxBytes: 64 }
  const original = JSON.stringify
  let snapshot
  try {
    JSON.stringify = unexpected
    snapshot = snapshotToolSchema({ a: 1 }, limits)
  } finally { JSON.stringify = original }
  expect(snapshot).toEqual({ a: 1 })
  expect(() => snapshotToolSchema({ a: 1 }, { ...limits, maxNodes: 1 })).toThrow(TypeError)
})

it.each(["direct", "batch"])("reads post-policy feedback separately for diagnostic and content (%s)", async path => {
  const trace: string[] = []
  let reads = 0
  const policy: ToolInterceptor = {
    name: "review",
    after: async () => ({
      get kind() { trace.push("kind"); return "block" as const },
      get feedback() {
        trace.push("feedback")
        return [{ type: "text" as const, text: ++reads === 1 ? "diagnostic" : "published" }]
      },
      get code() { trace.push("code"); return "DENY" },
      get unused(): never { return unexpected() },
    }),
  }
  if (path === "direct") {
    const catalog = new ToolRegistry()
    catalog.register(tool)
    const result = await dispatchToolCall({ call, position, catalog, signal, interceptors: [policy] })
    expect(result).toMatchObject({ error: { message: "diagnostic" }, content: [{ text: "published" }] })
  } else {
    const result = await reviewEffects([0], { isError: false, value: 1, content: [] }, context, [policy], [], undefined, unexpected)
    expect(result.review).toMatchObject({ value: { messageText: ["diagnostic"], feedback: [{ text: "published" }] } })
  }
  expect(trace).toEqual(["kind", "kind", "feedback", "code", "feedback"])
})

it.each([true, false])("reads only the used replacement fields on a failed=%s result", async failed => {
  const trace: string[] = []
  const policy: ToolInterceptor = {
    name: "replace",
    after: async () => ({
      get kind() { trace.push("kind"); return "replace" as const },
      get content() { trace.push("content"); return [] },
      get meta() { trace.push("meta"); return {} },
      get unused(): never { return unexpected() },
    }),
  }
  const result = failed ? { isError: true as const, content: [], error: { message: "bad", code: "BAD" } }
    : { isError: false as const, content: [], value: { count: 1 } }
  await reviewEffects([0], result, context, [policy], [], undefined, unexpected)
  expect(trace).toEqual(["kind", "kind", "content", ...(failed ? ["content"] : []), "meta", "meta"])
  expect(Object.isFrozen(result)).toBe(false)
  if (!result.isError) result.value.count++
})

it.each(["render", "meta"])("assimilates a thenable once and projects %s errors using messageOf", async key => {
  const trace: string[] = []
  const value = {
    get then() {
      trace.push("then")
      return function(this: unknown, resolve: (output: number) => void) {
        trace.push(this === value ? "receiver" : "wrong")
        resolve(1)
      }
    },
  }
  const failure = Object.defineProperty(new Error(), "message", {
    get() { trace.push("message"); return "broken" },
  })
  const body = { ...tool, execute: () => value, [key]: () => { throw failure } } as unknown as ToolDefinition
  const result = await execute({ call, tool: body, args: {} }, 1, 1, signal)
  expect(result.renderError).toBe("broken")
  expect(trace).toEqual(["then", "receiver", "message", "message"])
})

it("reads a non-callable then accessor once before inspecting returned JSON descriptors", async () => {
  let reads = 0
  const result = { get then() { reads++; return 1 } }
  await execute({ call, tool: { ...tool, execute: () => result }, args: {} }, 1, 1, signal)
  expect(reads).toBe(1)
})

it("accepts with one kind read and keeps a getter throw by identity", async () => {
  const trace: string[] = []
  const cause = new Error("verdict")
  const errors: unknown[] = []
  const policy: ToolInterceptor = {
    name: "review",
    after: async () => ({
      get kind() {
        trace.push("kind")
        if (trace.length > 1) throw cause
        return "accept" as const
      },
      get unused(): never { return unexpected() },
    }),
  }
  const review = () => reviewEffects([0], { isError: false, value: undefined, content: [] }, context, [policy], errors, undefined, unexpected)
  expect((await review()).review).toEqual({ kind: "return", value: { kind: "accept" } })
  expect((await review()).review).toEqual({ kind: "throw", error: 0 })
  expect(errors[0]).toBe(cause)
  expect(trace).toEqual(["kind", "kind"])
})

it("retains context order and the block identity for mixed addContext calls", async () => {
  const block = { type: "text", text: "second" } as const
  const mixed: ToolDefinition = {
    ...tool,
    execute(_, ctx) {
      ctx.addContext("first")
      ctx.addContext([block])
      ctx.concludeTurn()
      return 42
    },
  }
  const result = await execute({ call, tool: mixed, args: {} }, 1, 1, signal)
  expect(result.additionalContext).toEqual([{ type: "text", text: "first" }, block])
  expect(result.additionalContext?.[1]).toBe(block)
  expect(result.concludesTurn).toBe(true)
})

it("forwards unparsed program values and reads a parser once with its receiver", () => {
  const value = {}
  expect(replacementValue(tool, value)).toBe(value)
  expect(concurrency(tool, value)).toBe(false)
  const trace: string[] = []
  const parser = {
    ...tool,
    get parse() {
      trace.push("read")
      return function (this: ToolDefinition, input: unknown) {
        trace.push(this === parser ? "parser" : "wrong receiver")
        return input
      }
    },
  }
  expect(replacementValue(parser, value)).toBe(value)
  expect(trace).toEqual(["read", "parser"])
})

it("constructs post-tool error and duration fields only when present on the Rust wave", () => {
  const project = (result: object, start?: number) => effectReceipt<Record<string, unknown>>(
    "resultWave", { lifecycle: {} }, {}, {
      fields: { toolCallId: call.callId, result }, toolClock: { start, end: 23.5 },
    }, signal, unexpected, (_callbacks: unknown, { payload }: { payload: object }) => payload,
  )
  const error = { code: "denied", message: "unavailable" }
  const failed = { isError: true, error }
  const payload = project(failed, 4)
  expect(payload.result).toBe(failed)
  expect(payload.error).toBe(error)
  expect(payload.durationMs).toBe(19.5)
  const success = { isError: false, error }
  expect(project(success)).toStrictEqual({ toolCallId: call.callId, result: success })
})

it("stops descriptor capture at the first throwing trap and preserves its identity", () => {
  const trace: PropertyKey[] = []
  const fault = Object.create(null) as object
  const schema = new Proxy({ first: true, second: true }, {
    getOwnPropertyDescriptor(_target, key): never {
      trace.push(key)
      throw fault
    },
  })
  let caught: unknown
  try { snapshotToolSchema(schema) } catch (error) { caught = error }
  expect(caught).toBe(fault)
  expect(trace).toEqual(["first"])
  for (const root of [null, [], "text", false]) {
    expect(() => snapshotToolSchema(root)).toThrow("Expected a JSON object")
  }
})
