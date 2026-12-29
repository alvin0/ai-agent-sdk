import { expect, it, vi } from "vitest"
import { streamDelivery } from "../../../packages/core/src/internal/rust-host/run-engine-stream.ts"

function terminal() {
  const controller = new AbortController()
  const observerError = new Error("terminal observer rejected")
  const finalize = vi.fn(async () => { throw observerError })
  const abort = vi.fn()
  controller.signal.addEventListener("abort", abort)
  let finish!: () => void
  const pending = new Promise<never>(resolve => { finish = () => resolve(finalize()) })
  controller.signal.addEventListener("abort", finish)
  const events = { take: () => "", close: vi.fn(), free: vi.fn() }
  const delivery = streamDelivery(events, controller)
  const handle = delivery.expose("run", "trace", pending)
  return { handle, events, finish, abort, finalize, observerError }
}

it("retains one canonical observer error and cleanup when sealing is repeated", async () => {
  const { handle, events, abort, finalize, observerError } = terminal()
  const seen = Promise.allSettled([handle.report, handle.result, handle.toolSourceSnapshots])
  const first = handle.seal()
  expect(handle.seal()).toBe(first)
  expect(finalize).toHaveBeenCalledTimes(1)
  expect(abort).toHaveBeenCalledTimes(1)
  const rejected = await seen
  expect(finalize).toHaveBeenCalledTimes(1)
  for (const artifact of rejected) {
    expect(artifact.status).toBe("rejected")
    if (artifact.status === "rejected") expect(artifact.reason).toBe(observerError)
  }
  expect(events.free).toHaveBeenCalledTimes(1)
})

it("passes the observer failure to a pending reader and retains it across later seals", async () => {
  const { handle, events, finalize, finish, observerError } = terminal()
  const read = handle[Symbol.asyncIterator]().next()
  const seen = Promise.allSettled([handle.report, handle.result, read])
  finish()
  await handle.eventsSettled
  expect(handle.seal()).toBe(handle.report)
  expect(handle.seal()).toBe(handle.report)
  for (const artifact of await seen) {
    expect(artifact.status).toBe("rejected")
    if (artifact.status === "rejected") expect(artifact.reason).toBe(observerError)
  }
  expect(finalize).toHaveBeenCalledTimes(1)
  expect(events.free).toHaveBeenCalledTimes(1)
})
