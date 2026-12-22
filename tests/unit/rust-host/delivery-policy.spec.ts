import { AgentRunError } from "../../../packages/core/src/agent/accounting/error.ts"
import { requireEmbeddingRuntime } from "../../../packages/core/src/embedding/rust.ts"
import { expect, it, vi } from "vitest"
import { streamDelivery } from "../../../packages/core/src/internal/rust-host/run-engine-stream.ts"
import { createNamedRegistryAdapterStore } from "../../../packages/core/src/internal/rust-host/registry-route-store.ts"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"
import { effectReceipt } from "../../../packages/core/src/internal/rust-host/run-effect-binding.ts"

const captureBatchVectors = (vectors: unknown[]) => effectReceipt<{ indexes: number[]; flags: unknown[]; values: number[][] }>("embedding", "captureVectors", vectors)
const projectVectorOrder = (...args: unknown[]) => effectReceipt<number[][]>("embedding", "projectVectors", ...args)

it("delivers the encoded tail, then closing events by identity and the exact failure", async () => {
  const tail = { type: "tail" }
  const closing = { type: "closing" }
  const delivery = streamDelivery({ take: () => JSON.stringify([tail]), close() {} }, new AbortController())
  const reason = new Error("failed")
  const handle = delivery.expose("run", "trace", Promise.reject(reason))
  delivery.closingEvent(closing as never)
  await expect(handle.report).rejects.toBe(reason)
  await handle.eventsSettled
  const reader = handle[Symbol.asyncIterator]()
  const second = handle[Symbol.asyncIterator]()
  await expect(second.next()).rejects.toThrow("an agent run handle can only be iterated once")
  expect((await reader.next()).value).toEqual(tail)
  expect((await reader.next()).value).toBe(closing)
  await expect(reader.next()).rejects.toBe(reason)
})

it("suppresses closing events and drain failure after sealing", async () => {
  const delivery = streamDelivery({ take: () => "null", close() {} }, new AbortController())
  const handle = delivery.expose("run", "trace", Promise.reject(undefined))
  await expect(handle.seal()).rejects.toBeUndefined()
  delivery.closingEvent({ type: "late" } as never)
  await handle.eventsSettled
  await expect(handle[Symbol.asyncIterator]().next()).resolves.toMatchObject({ done: true })
})

it("asks the topology even for an empty store and surfaces carrier RangeErrors", () => {
  const binding = requireRustRuntime() as unknown as {
    NamedRegistryRoutes: new () => { get(route: string): number; exchange(input: string): Uint32Array; free?(): void }
  }
  const lookup = vi.spyOn(binding.NamedRegistryRoutes.prototype, "get")
  const topology = new binding.NamedRegistryRoutes()
  try {
    expect(createNamedRegistryAdapterStore().has("missing")).toBe(false)
    expect(lookup).toHaveBeenCalledWith("missing")
    // A rejected exchange and counter exhaustion share the binding's None result.
    const rejected = () => topology.exchange("[[],[],[17]]")
    expect(rejected).toThrow(RangeError)
    expect(rejected).toThrow("Registry has exhausted its slots")
  } finally {
    lookup.mockRestore()
    topology.free?.()
  }
})

it("uses Rust's exact truncation indexes and explicit cached and fresh offsets", () => {
  const captured = captureBatchVectors([
    { index: 8, values: [1], truncated: 1 as unknown as boolean },
    { index: 4, values: [2], truncated: true },
    { index: 7, values: [3] },
  ])
  const truncated = requireEmbeddingRuntime().coreJsGlue('coreSurface', ['truncatedIndexes', [captured.indexes, captured.flags]])
  expect(truncated).toEqual([4])
  const cached = [[8], [9]]
  const output = projectVectorOrder([[1, 1], [1, 5, 2]], new Map([[5, { vectors: captured.values }]]), cached)
  expect(output[0]).toBe(cached[1])
  expect(output[1]).toBe(captured.values[2])
})

it("captures live provider vector fields in order and stops at the first throwing read", () => {
  const reads: string[] = []
  const failure = new RangeError("values")
  const values = [1, 2]
  const vector = (n: number) => ({
    get index() { reads.push(`index:${n}`); return n },
    get values() {
      reads.push(`values:${n}`)
      if (n === 1) throw failure
      return values
    },
    get truncated() { reads.push(`truncated:${n}`); return false },
  })
  let caught: unknown
  try { captureBatchVectors([vector(0), vector(1), vector(2)]) }
  catch (error) { caught = error }
  expect(caught).toBe(failure)
  expect(reads).toEqual(["index:0", "values:0", "truncated:0", "index:1", "values:1"])
})

it("keeps rejected stream values and finalized reports by identity", async () => {
  const report = { toolSourceSnapshots: [] }
  const failure = Object.assign(Object.create(AgentRunError.prototype), { report })
  for (const reason of [undefined, null, false, 0, "failure", { report }, failure]) {
    const delivery = streamDelivery({ take: () => "null", close() {} }, new AbortController())
    const handle = delivery.expose("run", "trace", Promise.reject(reason))
    if (reason === failure) await expect(handle.report).resolves.toBe(report)
    else await expect(handle.report).rejects.toBe(reason)
    await handle.eventsSettled
  }
})

it("preserves abort codes and shares a single reason when sealing a stream", () => {
  for (const code of [undefined, "USER_CANCELLED"]) {
    const controller = new AbortController()
    const delivery = streamDelivery({ take: () => "null", close() {} }, controller)
    const handle = delivery.expose("run", "trace", new Promise<never>(() => {}))
    handle.abort({ code })
    expect(controller.signal.reason).toBeInstanceOf(Error)
    expect(controller.signal.reason.message).toBe("Agent run was aborted")
    expect(Object.keys(controller.signal.reason)).toEqual(code ? ["code"] : [])
    expect(controller.signal.reason.code).toBe(code)
  }
  const controller = new AbortController()
  const sealing = new AbortController()
  const stream = streamDelivery({ take: () => "null", close() {} }, controller, sealing)
  const handle = stream.expose("run", "trace", new Promise<never>(() => {}))
  expect(handle.seal()).toBe(handle.report)
  expect(sealing.signal.reason).toBe(controller.signal.reason)
  expect(sealing.signal.reason).toMatchObject({
    message: "Runtime close sealed an unsettled agent run", code: "RUNTIME_OPERATION_ABORTED",
  })
})

it("keeps opaque provider identities separate from literal NUL and unpaired UTF-16 keys", () => {
  const routes = createNamedRegistryAdapterStore()
  const keys = ["\u0000#", "\ud800", "\ud801", {}, {}] as unknown as string[]
  const rows = keys.map(id => ({ provider: { id } } as Parameters<typeof routes.set>[1]))
  keys.forEach((id, index) => routes.set(id, rows[index]!))
  expect(Array.from(routes.values())).toEqual(rows)
  keys.forEach((id, index) => expect(routes.get(id)).toBe(rows[index]))
  routes.delete(keys[3]!)
  expect(routes.has(keys[3]!)).toBe(false)
  expect(routes.get(keys[4]!)).toBe(rows[4])
})

it("defines record fields even when an inherited code property blocks assignment", () => {
  const prototype = Object.prototype
  const prior = Object.getOwnPropertyDescriptor(prototype, "code")
  const writes: unknown[] = []
  const sources: object[] = []
  try {
    for (const descriptor of [
      { set(value: unknown) { writes.push(value) } },
      { value: "inherited", writable: false },
    ]) {
      Object.defineProperty(prototype, "code", { configurable: true, ...descriptor })
      // Inspect the literal before Object.assign writes to its target.
      const assign = Object.assign
      try {
        Object.assign = ((target: object, ...values: object[]) => {
          if (target instanceof Error && target.message === "Runtime close sealed an unsettled agent run") {
            sources.push(...values)
            return target
          }
          return assign(target, ...values)
        }) as typeof Object.assign
        effectReceipt("sealStream")
      } finally {
        Object.assign = assign
      }
    }
  } finally {
    if (prior) Object.defineProperty(prototype, "code", prior)
    else Reflect.deleteProperty(prototype, "code")
  }
  expect(writes).toEqual([])
  expect(sources).toHaveLength(2)
  for (const source of sources) expect(Object.getOwnPropertyDescriptor(source, "code")).toEqual({
    writable: true, configurable: true, enumerable: true, value: "RUNTIME_OPERATION_ABORTED",
  })
})

it("uses ordinary instanceof when the constructor has no inherited hasInstance", () => {
  function Detached() {}
  const report = {}
  const failure = Object.assign(Object.create(Detached.prototype), { report })
  Object.setPrototypeOf(Detached, null)
  expect(effectReceipt("rejectedReport", failure, Detached)).toBe(report)
  const other = { report }
  let rejected: unknown
  try { effectReceipt("rejectedReport", other, Detached) } catch (error) { rejected = error }
  expect(rejected).toBe(other)
})

it("rejects a non-callable constructor without an instance hook", () => {
  let failure: unknown
  try { effectReceipt("rejectedReport", {}, {}) } catch (error) { failure = error }
  expect(failure).toBeInstanceOf(TypeError)
  expect(failure).toMatchObject({ message: "Constructor must be a function", code: "ERR_NAPI_CONS_FUNCTION" })
})

it("defines single computed keys without consulting Object.prototype", () => {
  const binding = requireRustRuntime()
  const value = {}
  const project = (key: string) => binding.coreJsGlue("terminalAccounting", [
    "optional", {}, { [key]: value }, key, (v: unknown) => v,
  ]) as object
  const key = "dynamicRecordProbe"
  let writes = 0
  const records = []
  try {
    for (const descriptor of [{ set() { writes++ } }, { value: null, writable: false }]) {
      Object.defineProperty(Object.prototype, key, { configurable: true, ...descriptor })
      records.push(project(key))
    }
  } finally {
    Reflect.deleteProperty(Object.prototype, key)
  }
  expect(writes).toBe(0)
  for (const [name, record] of [[key, records[0]], [key, records[1]], ["__proto__", project("__proto__")]] as const) {
    expect(Object.getPrototypeOf(record)).toBe(Object.prototype)
    expect(Object.getOwnPropertyDescriptor(record, name)).toEqual({ value, writable: true, enumerable: true, configurable: true })
  }
})

it("checks constructor callability before reading hasInstance and uses intrinsic errors", () => {
  const Original = TypeError
  let reads = 0
  const invalid = { get [Symbol.hasInstance]() { reads++; return () => true } }
  const errors: unknown[] = []
  try {
    globalThis.TypeError = class Replacement extends Original {} as TypeErrorConstructor
    for (const ctor of [null, undefined, invalid, 1]) {
      try { effectReceipt("rejectedReport", {}, ctor) } catch (error) { errors.push(error) }
    }
  } finally { globalThis.TypeError = Original }
  expect(reads).toBe(0)
  expect(errors).toHaveLength(4)
  for (const [index, error] of errors.entries()) {
    expect(Object.getPrototypeOf(error)).toBe(Original.prototype)
    expect(error).toMatchObject(index < 2
      ? { message: "Cannot convert undefined or null to object" }
      : { message: "Constructor must be a function", code: "ERR_NAPI_CONS_FUNCTION" })
  }
})
