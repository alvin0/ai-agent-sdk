import { runToolAround } from "../../../packages/core/src/internal/rust-host/run-tool-around.ts"
import { beforeEach, expect, it } from "vitest"
import { sourceDiagnostics } from "./source-diagnostics.ts"
import { effectReceipt } from "../../../packages/core/src/internal/rust-host/run-effect-binding.ts"
import { defineTool, type ToolDefinition } from "../../../packages/core/src/agent/tool/definition.ts"
import { ToolRegistry } from "../../../packages/core/src/agent/tool/registry.ts"
import { dispatchToolCall, prepareToolCall, type ToolCallRequest, type ToolInterceptor } from "../../../packages/core/src/agent/tool/pipeline-contract.ts"
import { snapshotToolSchema } from "../../../packages/core/src/agent/tool/schema-snapshot.ts"
import { beforeInvocation } from "./tool-engine-entry.ts"
import { toolPolicyPort } from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import { reviewEffects } from "../../../packages/core/src/internal/rust-host/run-tool-after.ts"
import { settleTools } from "../../../packages/core/src/internal/rust-host/run-effect-lifetime.ts"
import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { AgentSdkError } from "../../../packages/core/src/errors/agent-sdk-error.ts"
import { concurrency } from "../../../packages/core/src/internal/rust-host/run-engine-tools.ts"
import { execute, prepare as prepareEngineCall } from "./tool-engine-entry.ts"
import type { Epoch } from "../../../packages/core/src/internal/rust-host/run-interceptors.ts"

beforeEach(sourceDiagnostics)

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
  expect(toolFlow("authorityParse", tool, value)).toBe(value)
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
  expect(toolFlow("authorityParse", parser, value)).toBe(value)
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
it("preserves the synchronous tool boundary and the single thenable adoption turn", async () => {
  const trace: string[] = []
  const body: ToolDefinition = {
    ...tool,
    execute(_, ctx) {
      expect(ctx.concludeTurn.name).toBe("concludeTurn")
      expect(ctx.addContext.length).toBe(1)
      trace.push("body")
      return {
        get then() {
          trace.push("get then")
          return (resolve: (value: number) => void) => { trace.push("resolve"); resolve(1) }
        },
      } as unknown as Promise<number>
    },
    render() { trace.push("render"); return [] },
    meta() { trace.push("meta"); return {} },
  }
  const pending = execute({ tool: body, call, args: {} }, 1, 1, signal)
  expect(trace).toEqual(["body", "get then"])
  await Promise.resolve()
  expect(trace).toEqual(["body", "get then", "resolve"])
  await Promise.resolve()
  expect(trace).toEqual(["body", "get then", "resolve", "render", "meta"])
  expect((await pending).value).toBe(1)
})

it("retains a thrown getter by identity across a synchronous nested after chain", async () => {
  const trace: string[] = []
  const errors: unknown[] = []
  const cause = Object.create(null) as object
  const policies: ToolInterceptor[] = [
    { name: "outer", after(_, __, next) { trace.push("outer"); return next() } },
    { name: "inner", async after() {
      trace.push("inner")
      return { get kind(): never { trace.push("kind"); throw cause } } as { kind: "accept" }
    } },
  ]
  const pending = reviewEffects([0, 1], { isError: false, content: [], value: 1 }, context, policies, errors, undefined, unexpected)
  expect(trace).toEqual(["outer", "inner"])
  await Promise.resolve()
  expect(trace).toEqual(["outer", "inner", "kind"])
  expect(errors[0]).toBe(cause)
  expect(await pending).toEqual({ review: { kind: "throw", error: 0 } })
})

it("keeps tool input and result accessors ordered and skips metadata on render failure", () => {
  const reads: string[] = []
  const definition: ToolDefinition = {
    ...tool,
    get omitResultValue(): true { reads.push("omit"); return true },
    execute(_, ctx) {
      reads.push("execute")
      ctx.addContext("note")
      ctx.concludeTurn()
      return 7
    },
    render() { reads.push("render"); throw new Error("render failed") },
    meta() { reads.push("meta"); return {} },
  }
  const output = execute({
    get call() { reads.push("call"); return call },
    get tool() { reads.push("tool"); return definition },
    get args() { reads.push("args"); return {} },
  }, 1, 2, signal, () => { reads.push("expired"); return false })
  expect(reads).toEqual(["call", "tool", "args", "execute", "expired", "omit", "render"])
  expect(output).toMatchObject({
    value: undefined, renderedValue: true, renderError: "render failed",
    additionalContext: [{ type: "text", text: "note" }], concludesTurn: true,
  })
})

function directFailure(expression: () => unknown) {
  try { expression() } catch (cause) {
    expect(cause).toBeInstanceOf(TypeError)
    return String(cause)
  }
  throw new Error("expected a direct TypeError")
}

async function permissionError(permission: unknown) {
  const errors: unknown[] = []
  const port = toolPolicyPort([{ permission } as ToolInterceptor], {
    context: () => context, replace: unexpected,
    error: cause => errors.push(cause) - 1, getError: id => errors[id],
  })
  await port.perform([{ kind: "permission", args: 0, policy: 0 }])
  expect(errors).toHaveLength(1)
  return errors[0]
}

it.each([null, undefined])("preserves member diagnostics for %s hook replies", async value => {
  const reply = value as unknown as { kind: string, decision: string }
  const errors: unknown[] = []
  const policy = { after: async () => value } as unknown as ToolInterceptor
  await reviewEffects([0], { isError: false, value: 1, content: [] }, context, [policy], errors, undefined, unexpected)
  expect(String(errors[0])).toBe(directFailure(() => reply.kind))
  expect(String(await permissionError(async () => value))).toBe(directFailure(() => reply.decision))
})

it("preserves non-callable diagnostics without reading the member twice", async () => {
  let calls = 0
  let reads = 0
  function read() {
    return ++reads === 1 ? 17 as unknown as () => void : () => { calls++ }
  }
  const handler = { get call() { return read() } }
  const expectedCall = directFailure(() => handler.call())
  reads = 0
  expect(String(await permissionError(handler))).toBe(expectedCall)
  expect({ reads, calls }).toEqual({ reads: 1, calls: 0 })

  const policy = { before: unexpected, get rewritesArguments() { return read() } }
  const effect = { kind: "invoke" as const, args: 0, invocation: 1, epoch: 1 as Epoch, policy: 0, review: false }
  const caps = { context: () => context, replace: unexpected, error: unexpected, getError: unexpected }
  reads = 0
  const expected = directFailure(() => policy.rewritesArguments())
  reads = 0
  expect(directFailure(() => beforeInvocation(policy as unknown as ToolInterceptor, caps, effect))).toBe(expected)
  expect({ reads, calls }).toEqual({ reads: 1, calls: 0 })
})


it("identifies the failing decode expression", () => {
  expect(prepareEngineCall({ ...call, rawArguments: 17 } as unknown as ToolCallRequest, tool))
    .toEqual({ error: { decode: "call.rawArguments.trim is not a function" } })
  const parse = JSON.parse
  let result
  try {
    JSON.parse = 42 as unknown as typeof parse
    result = prepareEngineCall(call, tool)
  } finally {
    JSON.parse = parse
  }
  expect(result).toEqual({ error: { decode: "JSON.parse is not a function" } })
})

it.each([false, true])("matches int32y schema error precedence with execute present = %s", execute => {
  function rejected(parameters: unknown) {
    try {
      defineTool({ name: "read", description: "Read", parameters, ...(execute ? { execute: tool.execute } : {}) } as ToolDefinition)
    } catch (error) {
      expect(error).toBeInstanceOf(AgentSdkError)
      expect(error).toMatchObject({ code: "INVALID_TOOL", message: "tool definition is invalid" })
      return (error as Error).cause
    }
    throw new Error("expected admission failure")
  }
  let reads = 0
  const trap = new Error("schema trap")
  const parameters = new Proxy({}, { ownKeys() { reads++; throw trap } })
  expect(rejected(parameters)).toBe(execute ? trap : undefined)
  expect(reads).toBe(1)
  const large = rejected({ description: "x".repeat(5_000_000) })
  expect(large).toBeInstanceOf(TypeError)
  expect(large).toHaveProperty("message", "JSON data exceeds its byte bound")
  const scalar = rejected(42)
  expect(scalar).toBeInstanceOf(TypeError)
  expect(scalar).toHaveProperty("message", "Expected a JSON object")
})

it("identifies the source expression for each non-callable policy hook", async () => {
  const errors: unknown[] = []
  const policy = { before: {}, after: {} } as unknown as ToolInterceptor
  await reviewEffects([0], { isError: false, value: 1, content: [] }, context, [policy], errors, undefined, unexpected)
  expect(String(errors.shift())).toBe("TypeError: callback.call is not a function")
  const port = toolPolicyPort([policy], {
    context: () => context, replace: unexpected, error: cause => errors.push(cause) - 1, getError: id => errors[id],
  })
  await port.perform([{ kind: "invoke", args: 0, invocation: 1, epoch: 1 as Epoch, policy: 0, review: false }])
  expect(String(errors[0])).toBe("TypeError: invocationPort.hook.call is not a function")
})

it("preserves model-facing parser text and the catalog receiver", () => {
  const prepare = (catalog: unknown) => prepareToolCall({ catalog: catalog as ToolRegistry, signal, position, call })
  expect(directFailure(() => prepare({ get: 42 }))).toBe("TypeError: catalog.get is not a function")
  const result = prepare({ get: () => ({ ...tool, parse: 42 }) })
  expect(result.argumentFailure?.error.message).toBe("invalid arguments: tool.parse is not a function")
  expect(result.argumentFailure?.content).toEqual([{ type: "text", text: "Error: invalid arguments: tool.parse is not a function" }])
})

it("uses the engine's Reflect.apply TypeError for an unlabeled non-function", () => {
  const options = { call, catalog: { get: () => tool }, position, signal }
  for (const method of [undefined, 42, {}]) {
    const expected = directFailure(() => Reflect.apply(method as () => void, undefined, []))
    const hooks = { materializeToolArgument: () => ({}), position: method }
    expect(directFailure(() => toolFlow("prepareEffects", options, hooks))).toBe(expected)
  }
})

it("walks to the explicit schema limits before checking the fixed receipt", () => {
  const limits = { maxNodes: 5000, maxDepth: 8, maxObjectFields: 4, maxArrayItems: 1025, maxKeyBytes: 16, maxBytes: 50000 }
  const reads: string[] = []
  const items = new Proxy(Array.from({ length: 1025 }, () => 1), {
    getOwnPropertyDescriptor(target, key) {
      reads.push(String(key))
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  expect(directFailure(() => snapshotToolSchema({ items }, limits))).toBe("TypeError: JSON array exceeds its bound")
  expect(reads.at(-1)).toBe("1024")
  expect(reads).toHaveLength(1026)
  expect(directFailure(() => snapshotToolSchema({ items: [1] }, { ...limits, maxArrayItems: 0 })))
    .toBe("TypeError: Invalid JSON snapshot facts")
})

it("checks every descriptor tag and admits scalar bounds after output capture", () => {
  for (const key of [
    "execute", "parse", "render", "meta", "isConcurrencySafe", "experimentalProgramContext",
    "timeoutMs", "maxOutputTokens", "budgetExempt", "awaitsPerson", "completionExempt", "omitResultValue",
  ]) {
    expect(() => defineTool({ ...tool, [key]: "invalid" })).toThrow("tool definition is invalid")
  }
  const cause = new Error("output walk")
  const experimentalOutputSchema = new Proxy({}, { ownKeys() { throw cause } })
  try {
    defineTool({ ...tool, timeoutMs: 0, experimentalOutputSchema })
    expect.fail("invalid definition was published")
  } catch (error) {
    expect(error).toBeInstanceOf(AgentSdkError)
    expect((error as Error).cause).toBe(cause)
  }
  const result = defineTool({ ...tool, timeoutMs: 3_000_000_000, maxOutputTokens: 12 })
  expect(result.timeoutMs).toBe(2_147_483_647)
  expect(result.maxOutputTokens).toBe(12)
  expect(Object.isFrozen(result)).toBe(true)
  expect(Object.hasOwn(defineTool(tool), "timeoutMs")).toBe(false)
})

it.each([false, true])("frees the detached continuation after mailbox delivery (resume throws %s)", async fail => {
  const port = runToolAround([], {
    context: unexpected, getError: unexpected, fault: unexpected,
    execute: async () => ({ kind: "timedOut" as const }),
  })
  const events: unknown[] = []
  const failure = new Error("resume failed")
  const task = port.finishDetached({
    resume(packet) {
      events.push(JSON.parse(packet))
      if (fail) throw failure
      return JSON.stringify({ actions: [], done: true })
    },
    free() { events.push("free") },
  }, { id: 1, actions: [{ kind: "execute", slot: 2, args: 0, invocation: 4 }], done: false }, signal)
  if (fail) await expect(task).rejects.toBe(failure)
  else await expect(task).resolves.toBeUndefined()
  expect(events).toEqual([[{ slot: 2, receipt: { kind: "body", invocation: 4, outcome: { kind: "timedOut" } } }], "free"])
})

it("captures inherited methods once before schema traversal and preserves their receiver", () => {
  const trace: string[] = []
  const source = {
    name: "inherited", description: "Inherited",
    parameters: new Proxy({}, { ownKeys() { trace.push("schema"); return [] } }),
    timeoutMs: 42,
  }
  Object.setPrototypeOf(source, {
    get execute() {
      trace.push("execute")
      return function (this: unknown) { return this }
    },
    get parse() { trace.push("parse"); return undefined },
  })
  const result = defineTool(source as unknown as ToolDefinition)
  expect(trace).toEqual(["execute", "parse", "schema"])
  expect(Object.keys(result)).toEqual(["name", "description", "parameters", "execute", "timeoutMs"])
  expect(Reflect.apply(result.execute, null, [])).toBe(source)
})

it("reads a live Reflect.get exactly once per callback during admission", () => {
  const original = Reflect.get
  const keys: PropertyKey[] = []
  const input = { ...tool }
  try {
    Reflect.get = (target, key, receiver = target) => {
      if (target === input) keys.push(key)
      return original(target, key, receiver)
    }
    defineTool(input)
  } finally {
    Reflect.get = original
  }
  expect(keys).toEqual(["execute", "parse", "render", "meta", "isConcurrencySafe", "experimentalProgramContext"])
})

it("uses the installed TypeError and direct program reply labels", () => {
  const original = globalThis.TypeError
  const parse = JSON.parse
  const handle = { receive: () => '{"kind":"conclude"}' }
  let receive: unknown, conclude: unknown, json: unknown
  try {
    globalThis.TypeError = new Proxy(original, { construct: () => new Error("live constructor") })
    try { toolFlow("programReply", { receive: 42 }, {}, undefined) } catch (error) { receive = error }
    try { toolFlow("programReply", handle, {}, 42) } catch (error) { conclude = error }
    JSON.parse = 42 as never
    try { toolFlow("programReply", handle, {}, undefined) } catch (error) { json = error }
  } finally {
    JSON.parse = parse
    globalThis.TypeError = original
  }
  for (const [error, label] of [[receive, "handle.receive"], [conclude, "concludeTurn"], [json, "JSON.parse"]] as const) {
    expect(Object.getPrototypeOf(error)).toBe(TypeError.prototype)
    expect(String(error)).toBe(`TypeError: ${label} is not a function`)
  }
})

it("labels a non-callable detached resume and frees its handle", async () => {
  let freed = 0
  const port = runToolAround([], {
    context: unexpected, getError: unexpected, fault: unexpected,
    execute: async () => ({ kind: "timedOut" as const }),
  })
  const pending = port.finishDetached({ resume: 42 as never, free() { freed++ } },
    { id: 1, actions: [{ kind: "execute", slot: 2, args: 0, invocation: 4 }], done: false }, signal)
  await expect(pending).rejects.toEqual(new TypeError("handle.resume is not a function"))
  expect(freed).toBe(1)
})

it.each([null, undefined])("skips listener cleanup for a %s execution signal", execution => {
  const state = {
    host: {}, toolFaultSink() {}, index() {}, runProgramPort() {}, attachNestedToolPort() {},
    execution: signal as AbortSignal | null | undefined,
  }
  const close = toolFlow<() => void>("attach", state, {}, { signal, tools: [], errors: [] })
  state.execution = execution
  expect(close).not.toThrow()
})
