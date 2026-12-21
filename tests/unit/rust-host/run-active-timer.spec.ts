import { afterEach, expect, it, vi } from "vitest"
import { activeTimer } from "../../../packages/core/src/internal/rust-host/run-active-timer.ts"

afterEach(() => vi.useRealTimers())

it("charges work on both sides of a human wait and expires once", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] })
  const expire = vi.fn()
  const timer = activeTimer(100, expire)
  vi.advanceTimersByTime(30)
  timer.wait(true)
  vi.advanceTimersByTime(500)
  timer.wait(false)
  vi.advanceTimersByTime(69)
  expect(expire).not.toHaveBeenCalled()
  vi.advanceTimersByTime(1)
  timer.wait(true)
  timer.wait(false)
  vi.advanceTimersByTime(500)
  expect(expire).toHaveBeenCalledTimes(1)
})

it("cannot rearm a disposed timer when a delayed wait settles", () => {
  vi.useFakeTimers()
  const expire = vi.fn()
  const timer = activeTimer(10, expire)
  timer.wait(true)
  timer.dispose()
  timer.wait(false)
  expect(vi.getTimerCount()).toBe(0)
  vi.advanceTimersByTime(100)
  expect(expire).not.toHaveBeenCalled()
})
