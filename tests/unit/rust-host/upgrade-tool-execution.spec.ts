import { batch, call, fixture as open, round, say, tool } from "./upgrade-fixture"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { ToolCallId, createOperationId, type JsonValue } from "@alvin0/ai-agent-sdk-core"
import {
  createToolExecutionInterceptor, defineTool, dispatchToolCall, executionModeOf, localToolExecutionBackend,
  ToolRegistry, type ToolCallContext, type ToolExecutionBackend, type ToolExecutionResult,
  type ToolExecutionStore, type ToolOperationClaim,
} from "@alvin0/ai-agent-sdk-core/agent"

function answer(value: string): ToolExecutionResult {
  return { isError: false, value, content: [{ type: "text", text: value }] }
}

function failure(error: unknown) {
  const { code, message } = error as { code?: string; message: string }
  return { code: code ?? null, message }
}

function fixture(kind: string, log: unknown[]) {
  const controller = new AbortController()
  const records = new Map<string, ToolOperationClaim>()
  const store: ToolExecutionStore = {
    async claim(operation) {
      log.push(["claim", operation.operationId, operation.toolName, operation.args, operation.identity])
      expect(Object.isFrozen(operation)).toBe(true)
      const previous = records.get(operation.operationId)
      if (previous) return previous
      records.set(operation.operationId, { status: "unknown", operation })
      if (kind === "abort-claim") controller.abort()
      if (kind === "claim-failure") throw Error("claim failed")
      return { status: "claimed" }
    },
    async complete(operation, result) {
      log.push(["complete", result.isError])
      if (kind === "commit-failure") throw Error("write failed")
      records.set(operation.operationId, { status: "completed", operation, result })
    },
  }
  const backend: ToolExecutionBackend = {
    id: "custom", capabilities: localToolExecutionBackend.capabilities,
    async execute(request, local) {
      log.push(["execute", request.toolName, request.identity])
      if (kind === "remote") return answer("remote answer")
      if (kind === "backend-failure") throw Error("service failed")
      return local()
    },
  }
  return { store, backend, controller }
}

function identifier(kind: string) {
  if (kind === "invalid") return ""
  if (kind === "large") return "💡".repeat(257)
  return "bill/01"
}

async function scenario(kind: string) {
  const log: unknown[] = []
  const { store, backend, controller } = fixture(kind, log)
  if (kind === "aborted") controller.abort()
  const run = async (tenant: string, args: unknown) => {
    const adapter = createToolExecutionInterceptor({
      identity: { tenant }, operationId() { log.push("id"); return identifier(kind) },
      ...(kind === "local" ? {} : { backend }),
      ...(kind === "stateless" ? {} : { store }),
    })
    const call: ToolCallContext = {
      callId: ToolCallId("model-id"), toolName: "deliver", turn: 1, step: 2,
      rawArguments: JSON.stringify(args), args, tool: undefined, signal: controller.signal,
    }
    if (!adapter.around) throw Error("missing execution interceptor")
    try {
      const result = await adapter.around(call, async () => {
        log.push("local")
        return answer("local answer")
      })
      return result.isError ? result.error : result.value
    } catch (error) { return failure(error) }
  }
  const first = await run("tenant", { id: 7, key: "k" })
  const replay = await run("tenant", { key: "k", id: 7 })
  const conflict = await run("different", { id: 7, key: "k" })
  return { kind, first, replay, conflict, log }
}

async function policy() {
  const log: string[] = []
  const catalog = new ToolRegistry()
  catalog.register(defineTool({ name: "deliver", description: "Send", parameters: { type: "object" },
    execute() { log.push("local"); return "PRIVATE/DO_NOT_EXPORT~tool" } }))
  const backend: ToolExecutionBackend = {
    ...localToolExecutionBackend, id: "remote",
    async execute(request) {
      log.push("backend " + JSON.stringify(request.args))
      return answer("PRIVATE/DO_NOT_EXPORT~tool")
    },
  }
  const result = await dispatchToolCall({
    catalog, call: { callId: ToolCallId("a"), toolName: "deliver", rawArguments: "{}" },
    position: { turn: 1, step: 1 }, signal: new AbortController().signal,
    interceptors: [
      { name: "allow", before: async () => { log.push("before"); return { kind: "allow" } } },
      createToolExecutionInterceptor({ backend, identity: {}, operationId: () => "one" }),
      { name: "review", after: async () => {
        log.push("after")
        return { kind: "replace", content: [{ type: "text", text: "public" }] }
      } },
    ],
  })
  expect(JSON.stringify(result)).not.toContain("PRIVATE/DO_NOT_EXPORT~tool")
  return { log, content: result.content }
}

async function failingDispatch(kind: string) {
  const log: unknown[] = []
  const catalog = new ToolRegistry()
  catalog.register(defineTool({ name: "deliver", description: "Send", parameters: { type: "object" },
    execute() { log.push("local"); return "PRIVATE/DO_NOT_EXPORT~tool" } }))
  const { backend, store } = fixture(kind, log)
  const interceptor = createToolExecutionInterceptor({
    backend, store, identity: {}, operationId: () => identifier(kind),
  })
  try {
    const result = await dispatchToolCall({
      catalog, call: { callId: ToolCallId("a"), toolName: "deliver", rawArguments: "{}" },
      position: { turn: 1, step: 1 }, signal: new AbortController().signal,
      interceptors: [interceptor, { name: "inspect", after: async () => {
        log.push("after")
        return { kind: "accept" }
      } }],
    })
    return { kind, error: result.isError ? result.error : null, log }
  } catch (error) { return { kind, thrown: failure(error), log } }
}

async function failingSession(kind: string) {
  const log: unknown[] = []
  const { store, backend } = fixture(kind, log)
  const interceptor = createToolExecutionInterceptor({
    backend, store, identity: {}, operationId: () => identifier(kind),
  })
  const task = await open({
    def: { tools: [tool(() => { log.push("local"); return 1 }, "deliver")] },
    session: { interceptors: [interceptor, { name: "inspect", after: async () => {
      log.push("after")
      return { kind: "accept" }
    } }] },
    replies: [batch(call("request", "deliver")), round([say("ok")])],
  })
  try {
    const reply = await task.run()
    return { kind, text: reply.text, log }
  } catch (error) { return { kind, thrown: failure(error), log } }
}

async function replay() {
  const events: string[] = []
  const operations: unknown[] = []
  const { store } = fixture("local", operations)
  const adapter = createToolExecutionInterceptor({ identity: { user: 2 }, store, operationId: () => "id" })
  const layer = (name: string) => ({
    name,
    async around(_call: ToolCallContext, next: () => Promise<ToolExecutionResult>) {
      events.push("open " + name)
      const result = await next()
      events.push("close " + name + " " + String(result.isError ? result.error : result.value))
      return result
    },
  })
  const review = { name: "public", after: async () => {
    events.push("review")
    return { kind: "replace", content: [{ type: "text", text: "public" }] }
  } }
  const task = await open({
    def: { tools: [tool(() => { events.push("body"); return 7 }, "deliver")] },
    session: { interceptors: [layer("outer"), adapter, layer("inner"), review] },
    replies: [batch(call("a", "deliver")), round([say("ok")]), batch(call("b", "deliver")), round([say("ok")])],
  })
  await task.run("first")
  await task.run("again")
  return { events, operations }
}


async function groups(limit: number) {
  const running = new Set<string>()
  const started: string[] = []
  let maximum = 0
  const body = async (id: string) => {
    started.push(id)
    if (id === "x") expect(running.size).toBe(0)
    expect(running.has("x")).toBe(false)
    running.add(id)
    maximum = Math.max(maximum, running.size)
    await new Promise<void>(resolve => setImmediate(resolve))
    running.delete(id)
    if (id === "b") throw Error("missing")
    return 1
  }
  const calls = ["a", "b", "c", "x", "d"].map(id => call(id, id === "x" ? "solo" : "read"))
  const task = await open({
    def: { tools: [tool(body, "read", true), tool(body, "solo")] },
    session: { runtimeLimits: { maxParallelToolCalls: limit } },
    replies: [batch(...calls), round([say("ok")])],
  })
  const reply = await task.run()
  const results = task.events.filter(e => e.type === "tool-result").map(e => {
    const { call, result } = e as unknown as { call: { callId: string }; result: ToolExecutionResult }
    return [call.callId, result.isError]
  })
  return { limit, maximum, started, results, text: reply.text }
}

async function richResults() {
  const content = [{ type: "text" as const, text: "visible" }]
  const additionalContext = [{ type: "text" as const, text: "extra" }]
  const meta = { page: 3 }
  const results: ToolExecutionResult[] = [
    { content, additionalContext, meta, isError: false, value: { rows: 2 }, concludesTurn: true },
    { content, additionalContext, meta, isError: true, error: { code: "DECLINED", message: "not ready" } },
  ]
  const execution = createToolExecutionInterceptor({ identity: {}, operationId: () => "op" })
  if (!execution.around) throw Error("missing around")
  const signal = new AbortController().signal
  const input = { toolName: "deliver", args: {}, signal } as ToolCallContext
  const answers = []
  for (const value of results) answers.push(await execution.around(input, async () => value))
  return answers
}

async function classified() {
  const calls: unknown[] = []
  const catalog = new ToolRegistry()
  catalog.register(defineTool({
    name: "read", description: "Read", parameters: { type: "object" },
    parse(args) {
      if (!args || typeof args !== "object") throw Error("invalid")
      return args
    },
    isConcurrencySafe(args) { calls.push(args); return true },
    execute() { return "ok" },
  }))
  for (const args of [false, { id: 1 }]) {
    const result = await dispatchToolCall({
      catalog, call: { callId: ToolCallId("c"), toolName: "read", rawArguments: JSON.stringify(args) },
      position: { turn: 1, step: 1 }, signal: new AbortController().signal,
    })
    expect(result.isError).toBe(args === false)
  }
  return calls
}

async function exercise() {
  const cases = []
  for (const kind of ["local", "remote", "stateless", "invalid", "large", "claim-failure", "commit-failure",
    "backend-failure", "aborted", "abort-claim"]) cases.push(await scenario(kind))
  const read = defineTool({
    name: "read", description: "Read", parameters: { type: "object" }, execute() { return "" },
    isConcurrencySafe(args) { return (args as { parallel: boolean }).parallel },
  })
  const modes = [executionModeOf(undefined, null), executionModeOf(read, null),
    executionModeOf(read, { parallel: true }), executionModeOf(read, { parallel: false })]
  expect(createOperationId()).toMatch(/^[0-9a-f]{32}$/u)
  const failures = ["invalid", "claim-failure", "commit-failure", "backend-failure"]
  const dispatch = await Promise.all(failures.map(failingDispatch))
  const sessions = await Promise.all(failures.map(failingSession))
  const parallel = await Promise.all([1, 2, 3].map(groups))
  return { classified: await classified(), cases, modes, dispatch, sessions, parallel,
    policy: await policy(), replay: await replay(),
    rich: await richResults(), defaults: localToolExecutionBackend.capabilities }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "tool_execution.json"), "utf8"))
it("matches durable claims, reconciliation, backend selection and post-policy", async () => {
  expect(await exercise()).toEqual(expected)
})

type Encoding = { stored: string; supplied: string; result: string }
async function replayEncoded(pair: Encoding, place: "args" | "identity") {
  const { store, controller } = fixture("local", [])
  const run = async (text: string) => {
    const value: JsonValue = JSON.parse(text)
    const args = place === "args" ? { field: value } : {}
    const identity = place === "identity" ? { field: value } : {}
    const adapter = createToolExecutionInterceptor({ store, identity, operationId: () => "saved" })
    const call: ToolCallContext = {
      callId: ToolCallId("one"), toolName: "deliver", turn: 1, step: 2,
      rawArguments: JSON.stringify(args), args, tool: undefined, signal: controller.signal,
    }
    if (!adapter.around) throw Error("missing execution interceptor")
    try {
      const reply = await adapter.around(call, async () => answer(text))
      return reply.isError ? reply.error : reply.value
    } catch (error) { return failure(error).code }
  }
  expect(await run(pair.stored)).toBe(pair.stored)
  return run(pair.supplied)
}

it("compares durable arguments and identities by canonical JSON after store normalization", async () => {
  const file = join(dirname(parity), "operation_encoding.json")
  const pairs: Encoding[] = JSON.parse(readFileSync(file, "utf8"))
  for (const pair of pairs) {
    expect(await replayEncoded(pair, "args")).toBe(pair.result)
    expect(await replayEncoded(pair, "identity")).toBe(pair.result)
  }
})
