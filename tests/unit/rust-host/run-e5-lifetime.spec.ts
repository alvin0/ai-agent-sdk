import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { openEffects } from "./effect-fixture.ts"
import type * as policy from "../../../packages/core/src/internal/rust-host/run-tool-policy.ts"
import { expect, it, vi } from "vitest"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import { History } from "../../../packages/core/src/agent/history/history.ts"
import * as scopes from "../../../packages/core/src/internal/rust-host/run-abort-scope.ts"
import * as channels from "../../../packages/core/src/internal/rust-host/run-channels.ts"
import * as engine from "../../../packages/core/src/internal/rust-host/run-engine-effects.ts"
import { runTurnHost } from "../../../packages/core/src/internal/rust-host/run-turn-port.ts"
import { admitEntry } from "../../../packages/core/src/internal/rust-host/run-program-capabilities.ts"
import { execute } from "./tool-engine-entry.ts"

const config = { provider: "offline", model: "gpt-6-luna" }
const input = { ...config, messages: [] }
function model(next: () => Promise<IteratorResult<never>>, close: () => Promise<IteratorResult<never>>, report?: object) {
  const registry = new ModelRegistry()
  const signals: AbortSignal[] = []
  vi.spyOn(registry, "stream").mockImplementation(options => {
    signals.push(options.signal!)
    return {
      report: Promise.resolve(report),
      [Symbol.asyncIterator]: () => ({ next, return: close }),
    } as unknown as ReturnType<ModelRegistry["stream"]>
  })
  return { signals, port: openEffects(registry).model }
}

it.each([false, true])("leaves a rejected read attached for interruption (report %s)", async hasReport => {
  const reason = new Error("read")
  const close = vi.fn(async () => ({ done: true as const, value: undefined }))
  const report = hasReport ? { id: "original" } : undefined
  const { port, signals } = model(async () => { throw reason }, close, report)
  await expect(port.dispatch(1, input)).rejects.toBe(reason)
  expect(signals[0]!.aborted).toBe(false)
  expect(close).not.toHaveBeenCalled()
  const stamp = { at: "stop", monotonicMs: 5 }
  const receipt = await port.interrupted(stamp, 1000)
  if (report) expect(receipt.modelReport).toBe(report)
  else expect(receipt.modelTiming?.ended).toBe(stamp)
  expect(close).toHaveBeenCalledOnce()
  await port.close()
})

it("replaces an open stream synchronously without aborting or returning the old iterator", async () => {
  const close = vi.fn(async () => ({ done: true as const, value: undefined }))
  let resolve!: (value: IteratorResult<never>) => void
  const pending = new Promise<IteratorResult<never>>(done => { resolve = done })
  const next = vi.fn<() => Promise<IteratorResult<never>>>()
    .mockReturnValueOnce(pending)
    .mockResolvedValue({ done: true, value: undefined })
  const { port, signals } = model(next, close)
  const first = expect(port.dispatch(1, input)).rejects.toThrow()
  const second = port.dispatch(2, input)
  expect(next).toHaveBeenCalledTimes(2)
  expect(signals.map(signal => signal.aborted)).toEqual([false, false])
  resolve({ done: true, value: undefined })
  await first
  await expect(second).resolves.toMatchObject({ id: 2, eof: true })
  await port.close()
  expect(close).not.toHaveBeenCalled()
})

it.each([true, false])("failed open skips effects and propagates cleanup throws (%s)", async failDispose => {
  const disposeFailure = new Error("dispose")
  const dispose = vi.fn(() => { if (failDispose) throw disposeFailure })
  const scope = vi.spyOn(scopes, "runAbortScope").mockImplementation(controller => ({ signal: controller.signal, dispose }))
  const reason = new Error("open")
  const original = engine.runEffects
  const close = vi.fn()
  const effects = vi.spyOn(engine, "runEffects").mockImplementation((...args) => {
    const port = original(...args)
    return { ...port, close: async () => { close(); await port.close(); throw new Error("cleanup") } }
  })
  const channel = vi.spyOn(channels, "turnChannel").mockImplementation(() => { throw reason })
  try {
    const turn = runTurnHost({ config, registry: new ModelRegistry(), history: new History() })
    await expect(turn[Symbol.asyncIterator]().next()).rejects.toBe(failDispose ? disposeFailure : reason)
    expect(dispose).toHaveBeenCalledOnce()
    expect(close).not.toHaveBeenCalled()
  } finally {
    scope.mockRestore()
    channel.mockRestore()
    effects.mockRestore()
  }
})

it("keeps captured turn and inline options stable across repeated and deferred access", () => {
  const keys = ["nativeTools", "toolErrorRendering", "interceptors", "approvals", "contextSections",
    "maxModelResponseBytes", "userInput", "userInputTimeoutMs", "lifecycleHooks"]
  for (const purpose of ["Turn", "Agent"] as const) {
    const log: string[] = []
    const options = {
      get config() { log.push("config"); return { get model() { log.push("model"); return config.model } } },
      get bounds() { log.push("bounds"); return { get maxSteps() { log.push("maxSteps"); return 2 } } },
    }
    for (const key of keys) Object.defineProperty(options, key, { enumerable: true, get() { log.push(key) } })
    const { value } = admitEntry(options, purpose)
    for (let i = 0; i < 3; i++) {
      expect(value.config.model).toBe(config.model)
      expect(value.bounds.maxSteps).toBe(2)
      for (const key of keys) expect(Reflect.get(value, key)).toBeUndefined()
    }
    expect(log.sort()).toEqual([...keys, "config", "model", "bounds", "maxSteps"].sort())
  }
})

it("treats callable tool output as a synchronous result without invoking then", () => {
  const then = vi.fn((resolve: (output: string) => void) => resolve("done"))
  const prepared = { call: { callId: "1", toolName: "test" }, args: {}, tool: {
    name: "test", execute: () => Object.assign(() => {}, { then }),
  } } as unknown as Parameters<typeof execute>[0]
  const reply = execute(prepared, 1, 1, new AbortController().signal)
  expect(reply).not.toBeInstanceOf(Promise)
  expect(then).not.toHaveBeenCalled()
})

it("reads a replacement parser twice and calls the second with its receiver", async () => {
  const { effects, state: ports } = openEffects(new ModelRegistry(), undefined, undefined, { workTime: true } as never)
  // All runs share one table of host functions, so watch the table.
  const { host } = ports as unknown as { host: Pick<typeof policy, "toolPolicyPort"> }
  const policyPort = vi.spyOn(host, "toolPolicyPort")
  const log: string[] = []
  const tool = {
    get parse() {
      log.push("parse")
      if (log.length === 1) return () => { throw Error("first read") }
      return function(this: unknown, input: unknown) { expect(this).toBe(tool); return [input] }
    },
  }
  try {
    const id = toolFlow<number>("leaseStore", ports.leases, { tool: { tool }, context: {}, slot: 0 })
    const reply = await effects.perform({ kind: "toolPolicy", slot: 0, id: 1,
      actions: [{ kind: "fatal", message: "denied", code: "INVALID_APPROVAL" }] } as never)
    expect(reply.kind).toBe("toolPolicy")
    const replacement = policyPort.mock.calls[0]![1].replace(id, 42)
    expect(toolFlow<{tool:{args:unknown}}>("leaseCapability", ports.leases, replacement).tool.args).toEqual([42])
    expect(log).toEqual(["parse", "parse"])
  } finally {
    policyPort.mockRestore()
    await effects.close()
  }
})

it("reads awaitsPerson live and uses truthiness for every measured execution", async () => {
  const reads: number[] = []
  const tool = {
    name: "test", execute: () => "ok",
    get awaitsPerson() { reads.push(reads.length); return reads.length === 1 ? "yes" : 0 },
  }
  const port = engine.runEffects(new ModelRegistry(), { ...config, signal: new AbortController().signal },
    [tool] as unknown as Parameters<typeof engine.runEffects>[2], undefined, undefined,
    { workTime: true } as Parameters<typeof engine.runEffects>[5])
  try {
    for (const expected of ["person", "tool"]) {
      await port.perform({ kind: "executeTool", tool: 0, slot: 0, id: 1, step: 1, turn: 1,
        call: { callId: "1", toolName: "test", rawArguments: "{}" } } as Parameters<typeof port.perform>[0])
      expect(port.stamp().work?.changes?.[0]).toMatchObject({ kind: "start", work: expected })
    }
    expect(reads).toEqual([0, 1])
  } finally { await port.close() }
})

it("propagates the registry's synchronous throw unchanged before returning a pull", () => {
  const registry = new ModelRegistry()
  const reason = { origin: "registry" }
  const stream = vi.spyOn(registry, "stream").mockImplementation(function (this: ModelRegistry) {
    expect(this).toBe(registry)
    throw reason
  })
  const port = openEffects(registry).model
  try {
    port.dispatch(1, input)
    expect.unreachable()
  } catch (error) {
    expect(error).toBe(reason)
  }
  expect(stream).toHaveBeenCalledOnce()
  expect(port.openedModel).toBe(true)
})

it("records the registry request and report once and observes accounting getters in order", async () => {
  const registry = new ModelRegistry()
  const reads: string[] = []
  const report = { id: "original" }
  const replacement = { id: "recorded" }
  const stream = vi.spyOn(registry, "stream").mockImplementation(() => ({
    report: Promise.resolve(report),
    [Symbol.asyncIterator]: () => ({ next: async () => ({ done: true }) }),
  }) as never)
  const record = vi.fn(async () => ({
    get usageRequired() { reads.push("required"); return true },
    get usageUnavailable() { reads.push("unavailable"); return true },
    get report() { reads.push("report"); return replacement },
  }))
  const port = openEffects(registry, undefined, record as never).model
  const pull = port.dispatch(1, input)
  expect(record).not.toHaveBeenCalled()
  await expect(pull).resolves.toMatchObject({ eof: true })
  expect(record).toHaveBeenCalledOnce()
  expect(stream).toHaveBeenCalledOnce()
  expect(record.mock.calls[0]).toEqual([report, input])
  expect(reads).toEqual(["required", "unavailable", "report"])
  expect(port.accountingStop).toBe("required")
  expect(port.report).toBe(replacement)
  expect(port.reports).toEqual([replacement])
})

it("stops the ordered effect admission reads at the throwing getter", () => {
  const reason = { from: "stream limit" }
  const reads: string[] = []
  const direct = {
    get observation() { reads.push("observation"); return undefined },
    get logger() { reads.push("logger"); return undefined },
    get exactStreamLimit() { reads.push("exactStreamLimit"); throw reason },
    get publishEvents() { reads.push("publishEvents"); return false },
    get workTime() { reads.push("workTime"); return false },
  }
  try {
    openEffects(new ModelRegistry(), undefined, undefined, direct as never)
    expect.unreachable()
  } catch (error) {
    expect(error).toBe(reason)
  }
  expect(reads).toEqual(["observation", "logger", "exactStreamLimit"])
})

it("keeps separate conversation and session reads when building the provider correlation", () => {
  const reads: string[] = []
  const direct = {
    get agentId() { reads.push("agent"); return "agent" },
    get runId() { reads.push("run"); return "run" },
    get traceId() { reads.push("trace"); return "trace" },
    get parentSpanId() { reads.push("parent"); return "parent" },
    get conversationId() { reads.push("conversation"); return String(reads.length) },
  }
  const port = openEffects(new ModelRegistry(), undefined, undefined, direct as never).model
  expect(port.invocationContextForProvider()?.correlation).toMatchObject({ conversationId: "5", sessionId: "6" })
  expect(reads).toEqual(["agent", "run", "trace", "parent", "conversation", "conversation", "run", "conversation"])
})

it("propagates the host's strict-mode error when tools cannot be deleted", async () => {
  const target = Object.defineProperty({ ...config, signal: new AbortController().signal },
    "tools", { value: [], configurable: false })
  const port = engine.runEffects(new ModelRegistry(), target, [])
  let expected: TypeError | undefined
  try { delete (target as { tools?: unknown }).tools } catch (error) { expected = error as TypeError }
  try {
    expect(expected).toBeInstanceOf(TypeError)
    expect(() => port.projectProgramTools([])).toThrow(expected!)
  } finally { await port.close() }
})

it("requires an iterator when appending a question to a captured tool list", async () => {
  const reads: string[] = []
  const tools = {
    get [Symbol.iterator]() { reads.push("iterator"); return undefined },
    get length() { reads.push("length"); return 0 },
  }
  const direct = { programHost: { question: {} }, captureRequestCatalog: () => ({ tools, allSchemas: [] }) }
  const { effects } = openEffects(undefined, undefined, undefined, direct as never)
  try {
    const reply = await effects.perform({ kind: "captureModelCatalog", id: 1 } as never)
    expect(reply.kind).toBe("failure")
    expect(effects.errors[0]).toBeInstanceOf(TypeError)
    expect(reads).toEqual(["iterator"])
  } finally { await effects.close() }
})
