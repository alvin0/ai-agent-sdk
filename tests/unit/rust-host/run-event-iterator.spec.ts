import { describe, expect, it, vi } from "vitest"
import { runEventIterator } from "../../../packages/core/src/internal/rust-host/run-event-iterator.ts"

describe("Rust event batch iterator", () => {
  it("delivers concurrent next requests in order and waits for cleanup on return", async () => {
    let release!: () => void
    const ready = new Promise<void>(resolve => { release = resolve })
    const packets = ["", JSON.stringify([{ type: "text-delta", text: "first" }, { type: "text-delta", text: "second" }])]
    const port = {
      read: vi.fn(() => packets.shift() ?? "null"),
      wait: vi.fn(() => ready),
      stop: vi.fn(async () => {}),
      finish: vi.fn(async () => {}),
    }
    const stream = runEventIterator(port)
    const acquire = stream[Symbol.asyncIterator]
    expect(acquire()).toBe(stream)
    expect(acquire.call({})).toBe(stream)
    const first = stream.next()
    const second = stream.next()
    const returned = stream.return?.("complete")
    expect(port.stop).not.toHaveBeenCalled()
    release()
    expect(await first).toMatchObject({ done: false, value: { text: "first" } })
    expect(await second).toMatchObject({ done: false, value: { text: "second" } })
    expect(await returned).toEqual({ done: true, value: "complete" })
    expect(port.read).toHaveBeenCalledTimes(2)
    expect(port.stop).toHaveBeenCalledTimes(1)
    expect(port.finish).not.toHaveBeenCalled()
    expect(await stream.next()).toEqual({ done: true })
  })

  it("returns before starting without closing the shared producer", async () => {
    const port = {
      read: vi.fn(() => "null"),
      wait: vi.fn(async () => {}),
      stop: vi.fn(async () => {}),
      finish: vi.fn(async () => {}),
    }
    const stream = runEventIterator(port)
    expect(await stream.return?.()).toMatchObject({ done: true })
    expect(await stream.next()).toEqual({ done: true })
    expect(port.read).not.toHaveBeenCalled()
    expect(port.stop).not.toHaveBeenCalled()
    expect(port.finish).not.toHaveBeenCalled()
  })
})

it("does not expose buffered events after a queued throw", async () => {
  const port = {
    read: vi.fn(() => JSON.stringify([{ type: "first" }, { type: "second" }])),
    wait: vi.fn(async () => {}),
    stop: vi.fn(async () => {}),
    finish: vi.fn(async () => {}),
  }
  const stream = runEventIterator(port)
  expect(await stream.next()).toMatchObject({ done: false, value: { type: "first" } })
  const reason = new Error("stop")
  const failure = stream.throw!(reason)
  const trailing = stream.next()
  await expect(failure).rejects.toBe(reason)
  expect(await trailing).toEqual({ done: true })
  expect(port.read).toHaveBeenCalledTimes(1)
  expect(port.stop).toHaveBeenCalledTimes(1)
})

it("keeps thenable events opaque and awaits consumer return values", async () => {
  const value = { then: vi.fn(() => { throw new Error("assimilated") }) }
  const stop = vi.fn(async () => {})
  const iterator = runEventIterator({
    read: () => [value as never], stop, wait: async () => {}, finish: async () => {},
  })
  expect((await iterator.next()).value).toBe(value)
  expect(value.then).not.toHaveBeenCalled()
  await expect(iterator.return!(value)).rejects.toThrow("assimilated")
  expect(stop).toHaveBeenCalledOnce()
  expect(value.then).toHaveBeenCalledOnce()
  expect(await iterator.next()).toStrictEqual({ done: true, value: undefined })
})

it("resumes the producer only after the entire batch and preserves throw identity", async () => {
  const { pullBatches } = await import("../../../packages/core/src/internal/rust-host/host-executor.ts")
  const steps: unknown[] = []
  const failure = Object.freeze({ message: "consumer" })
  const controller = new AbortController()
  const source = pullBatches<number>(async emit => {
    try {
      steps.push(await emit([1, 2], controller, true, "closed"))
      steps.push(await emit([3], controller, true, "closed"))
    } catch (reason) {
      steps.push(reason)
      throw reason
    } finally { steps.push("released") }
  })
  const cursor = source[Symbol.asyncIterator]()
  expect(await cursor.next()).toEqual({ done: false, value: 1 })
  expect(await cursor.next()).toEqual({ done: false, value: 2 })
  expect(steps).toEqual([])
  expect(await cursor.next()).toEqual({ done: false, value: 3 })
  expect(steps).toEqual([true])
  await expect(cursor.throw!(failure)).rejects.toBe(failure)
  expect(steps).toEqual([true, false, "released"])
  expect(controller.signal.reason).toEqual(new Error("closed"))
})

it("delivers a buffered event before the next producer microtask", async () => {
  const events = [{ type: "tool-start" }, { type: "tool-result" }] as never[]
  const iterator = runEventIterator({
    read: () => events, wait: async () => {}, finish: async () => {}, stop: async () => {},
  })
  await iterator.next()
  const order: string[] = []
  const next = iterator.next().then(() => order.push("steer"))
  queueMicrotask(() => order.push("resume"))
  await next
  expect(order).toEqual(["steer", "resume"])
  await iterator.return?.()
})
