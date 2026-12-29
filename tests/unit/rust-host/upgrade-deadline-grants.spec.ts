import { expect, it } from "vitest"
import { atDeadline, BoundaryFailure } from "../../../packages/core/src/composition/lifecycle/bounded.ts"
import { createRuntimePlatform } from "../../../packages/core/src/platform/adapter.ts"
import { RuntimeResources } from "../../../packages/core/src/platform/resources.ts"

it.each(["failed", "aborted", "timed-out"] as const)("chooses the %s receipt and releases the observer", async kind => {
  const order: string[] = []
  let now = 1
  const resources = new RuntimeResources({ ...createRuntimePlatform(), monotonicNow() { return now } })
  const caller = new AbortController()
  const source = new Error("private")
  const safe = new Error("clean")
  try {
    const result = atDeadline(resources, 1001, () => {
      order.push("work")
      if (kind === "aborted") caller.abort(source)
      if (kind !== "failed") now = 1001
      throw source
    }, {
      caller: caller.signal,
      sanitizeFailure(error) {
        expect(error).toBe(source)
        order.push("sanitize")
        return safe
      },
    })
    order.push("queued")
    const reason: unknown = await result.catch((error: unknown) => error)
    expect(reason).toBeInstanceOf(BoundaryFailure)
    expect(reason).toMatchObject({ name: "BoundaryFailure", reason: kind })
    expect((reason as Error).cause).toBe(kind === "failed" ? safe : undefined)
    expect(order).toEqual(kind === "failed" ? ["queued", "work", "sanitize"] : ["queued", "work"])
    expect(resources.pendingTimers).toBe(0)
    expect(resources.pendingListeners).toBe(0)
  } finally { resources.close() }
})

it("retains a fractional millisecond while the clock is before the deadline", async () => {
  const resources = new RuntimeResources({ ...createRuntimePlatform(), monotonicNow: () => 0.9 })
  try {
    const token = {}
    expect(await atDeadline(resources, 1, () => token)).toBe(token)
    expect(resources.pendingTimers).toBe(0)
    expect(resources.pendingListeners).toBe(0)
  } finally { resources.close() }
})
