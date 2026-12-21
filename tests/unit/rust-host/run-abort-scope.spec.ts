import { afterEach, expect, it, vi } from "vitest"
import { runAbortScope } from "../../../packages/core/src/internal/rust-host/run-abort-scope.ts"

afterEach(() => vi.unstubAllGlobals())

it("relays parent cancellation and detaches a completed scope without AbortSignal.any", () => {
  const parent = new AbortController()
  const waiting = new AbortController()
  const finished = new AbortController()
  vi.stubGlobal("AbortSignal", {})
  const pending = runAbortScope(waiting, parent.signal)
  const closed = runAbortScope(finished, parent.signal)
  closed.dispose()
  const reason = new Error("Stop the request")
  parent.abort(reason)
  expect(pending.signal.reason).toBe(reason)
  expect(closed.signal.aborted).toBe(false)
  expect(runAbortScope(new AbortController(), parent.signal).signal.reason).toBe(reason)
})
