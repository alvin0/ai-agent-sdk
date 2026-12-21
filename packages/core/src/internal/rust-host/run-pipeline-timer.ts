import { activeTimer } from "./run-active-timer.ts"
import { waitForSettlement } from "../../async/index.ts"
import { executionTeardown, bodyTeardown } from "./run-settlement.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { deferred } from "./executor.ts"
import { runAbortScope } from "./run-abort-scope.ts"

type Result<T> = { kind: "settled"; value: T } | { kind: "expired" }

/** Hold one actual deadline across the callbacks in an admitted tool pipeline. */
export function runPipelineTimer(
  milliseconds: number, parent: AbortSignal, toolName: string, teardownMs: number,
  body?: { pipeline?: true },
) {
  const controller = new AbortController()
  const scope = runAbortScope(controller, parent)
  const wake = deferred<undefined>()
  const state = {
    controller, parent, milliseconds, signal: scope.signal, reason: undefined, wake, body,
    teardownMs, toolName, race, finishTimeout, executionTeardown, bodyTeardown,
  }
  const expired = () => toolFlow<boolean>("timerCheck", state)
  const timer = activeTimer(milliseconds, () => toolFlow<void>("timerFire", state))
  function disarm() { timer.dispose() }
  parent.addEventListener("abort", disarm, { once: true })

  function read<T>(invoke: (signal: AbortSignal) => T | Promise<T>,
    hold?: (reason: unknown) => Promise<unknown> | undefined,
  ): Result<T> | Promise<Result<T>> {
    return toolFlow("timerRead", state, invoke, hold)
  }

  async function race<T>(
    pending: Promise<T>, hold: ((reason: unknown) => Promise<unknown> | undefined) | undefined,
  ): Promise<Result<T>> {
    const settled = pending.then(
      value => ({ kind: "value" as const, value }),
      (error: unknown) => ({ kind: "error" as const, error }),
    )
    const first = await Promise.race([settled, wake.promise])
    return toolFlow<Result<T>>("timerRace", state, first, { pending, hold })
  }

  async function finishTimeout(cleanup: Promise<unknown>): Promise<{ kind: "expired" }> {
    return toolFlow("timerFinish", state, await waitForSettlement(cleanup, teardownMs))
  }

  function dispose() {
    disarm()
    parent.removeEventListener("abort", disarm)
    scope.dispose()
  }

  function watch(
    stop: (reason: Error) => Promise<unknown> | undefined,
    settled: () => void,
    failed: (error: unknown) => void,
  ): () => void {
    const callbacks = { stop, settled, failed }
    const expire = () => toolFlow<void>("timerWatch", state, callbacks)
    if (scope.signal.aborted) expire()
    else scope.signal.addEventListener("abort", expire, { once: true })
    return () => scope.signal.removeEventListener("abort", expire)
  }

  return { signal: scope.signal, expired, read, watch, dispose, wait: timer.wait }
}
