import { expect, it, vi } from "vitest"
import { deliveryReceipt, spanCorrelation, storeCommit, storeLoad, usageCounters } from "../../../packages/core/src/internal/rust-host/run-receipts.ts"
import { memberIdentity, turnIdentity } from "../../../packages/core/src/internal/rust-host/run-entropy.ts"

it("reads correlation and delivery properties once, including the fields after an invalid value", () => {
  const reads: PropertyKey[] = []
  const value = new Proxy({}, { get(_target, key) { reads.push(key) } })
  expect(() => spanCorrelation(value)).toThrow(TypeError)
  expect(reads).toEqual([
    "traceId", "spanId", "parentSpanId", "runId", "conversationId", "sessionId", "turnId", "modelCallId",
    "attemptId", "toolCallId", "providerRequestId",
  ])
  reads.length = 0
  expect(deliveryReceipt(value)).toEqual({ eventId: null, status: null, durable: null, boundary: null, reason: undefined })
  expect(reads).toEqual(["eventId", "status", "durable", "boundary", "reason"])
})

it("stops at the first invalid usage counter and keeps absent counters absent", () => {
  const later = vi.fn()
  const input = Object.defineProperty({ inputTokens: 2, outputTokens: Infinity }, "totalTokens", { get: later })
  expect(() => usageCounters(input)).toThrow(TypeError)
  expect(later).not.toHaveBeenCalled()
  expect(Reflect.ownKeys(usageCounters({ totalTokens: 2 }))).toEqual(["totalTokens"])
})

it("bounds store rows before reading indices and rejects accessors without invoking them", () => {
  const get = vi.fn()
  expect(() => storeCommit(Object.defineProperty({}, "revision", { get }))).toThrow(TypeError)
  const item = { id: "id", kind: "note", content: "body", createdAt: "start", updatedAt: "end" }
  const result = { revision: "1", snapshot: { version: 1, items: [item] } }
  expect(storeLoad(result, 1)).toEqual(result)
  const read = vi.fn()
  result.snapshot.items = new Proxy([item], {
    getOwnPropertyDescriptor(target, key) {
      read(key)
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  expect(() => storeLoad(result, 0)).toThrow(TypeError)
  expect(read.mock.calls).toEqual([["length"]])
  Object.defineProperty(item, "content", { get })
  expect(() => storeLoad(result, 1)).toThrow(TypeError)
  expect(get).not.toHaveBeenCalled()
  expect(() => storeCommit({ revision: "1", [Symbol()]: 1 })).toThrow(TypeError)
})

it.each([64, 80])("retries the entire %i-byte identity if either span is zero", size => {
  let attempts = 0
  const fill = vi.spyOn(globalThis.crypto, "getRandomValues").mockImplementation(buffer => {
    if (!(buffer instanceof Uint8Array) || buffer.length !== size) throw new Error("Unexpected draw")
    const bytes = buffer
    attempts++
    for (let i = 0; i < bytes.length; i++) bytes[i] = i + 1
    if (attempts === 1) bytes.fill(0, size - 16, size - 8)
    if (attempts === 2) bytes.fill(0, size - 8)
    return buffer
  })
  try {
    const ids = size === 64 ? turnIdentity() : memberIdentity()
    const parent = "spanId" in ids ? ids.spanId : ids.parentSpanId
    expect(fill).toHaveBeenCalledTimes(3)
    expect(parent).toHaveLength(16)
    expect(ids.firstModel.spanId).toHaveLength(16)
    expect(parent).not.toBe(ids.firstModel.spanId)
    expect(new Set([ids.runId, ids.traceId, ids.firstModel.modelCallId]).size).toBe(3)
  } finally { fill.mockRestore() }
})

it("completes bounded sleeps on one timer even if the host clock has fractional precision", async () => {
  const { createRustHost } = await import("../../../packages/core/src/internal/rust-host/index.ts")
  vi.useFakeTimers()
  const clock = vi.spyOn(performance, "now").mockReturnValue(10)
  try {
    const controller = new AbortController()
    const host = createRustHost()
    const short = host.sleep(1, controller.signal)
    clock.mockReturnValue(10.75)
    await vi.advanceTimersByTimeAsync(1)
    expect(vi.getTimerCount()).toBe(0)
    await short
    const large = host.sleep(2_147_483_648, controller.signal)
    clock.mockReturnValue(2_147_483_657.75)
    await vi.advanceTimersByTimeAsync(2_147_483_647)
    expect(vi.getTimerCount()).toBe(1)
    controller.abort(new Error("stop"))
    await expect(large).rejects.toThrow("stop")
    expect(vi.getTimerCount()).toBe(0)
  } finally {
    clock.mockRestore()
    vi.useRealTimers()
  }
})
