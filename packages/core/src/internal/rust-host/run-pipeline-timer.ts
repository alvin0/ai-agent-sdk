import { activeTimer } from "./run-active-timer.ts"
import { waitForSettlement } from "../../async/index.ts"
import { raceSettlement, expiryReason, cleanupTarget, teardownFailure } from "./tool-expiry.ts"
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
  let reason: Error | undefined
  const expired = () => reason !== undefined && scope.signal.reason === reason
  const wake = deferred<undefined>()
  const timer = activeTimer(milliseconds, () => {
    if (parent.aborted) return
    reason = expiryReason(milliseconds, body)
    controller.abort(reason)
    wake.resolve(undefined)
  })
  function disarm() { timer.dispose() }
  parent.addEventListener("abort", disarm, { once: true })

  function read<T>(invoke: (signal: AbortSignal) => T | Promise<T>,
    hold?: (reason: unknown) => Promise<unknown> | undefined,
  ): Result<T> | Promise<Result<T>> {
    if (expired()) {
      const cleanup = hold?.(reason)
      return cleanup === undefined ? { kind: "expired" } : finishTimeout(cleanup)
    }
    const pending = invoke(scope.signal)
    if (!(pending instanceof Promise)) return { kind: "settled", value: pending }
    return race(pending, hold)
  }

  async function race<T>(
    pending: Promise<T>, hold: ((reason: unknown) => Promise<unknown> | undefined) | undefined,
  ): Promise<Result<T>> {
    const settled = pending.then(
      value => ({ kind: "value" as const, value }),
      (error: unknown) => ({ kind: "error" as const, error }),
    )
    const first = await Promise.race([settled, wake.promise])
    return raceSettlement(first, expired, () => finishTimeout(cleanupTarget(hold?.(reason), pending)))
  }

  async function finishTimeout(cleanup: Promise<unknown>): Promise<{ kind: "expired" }> {
    if (!await waitForSettlement(cleanup, teardownMs)) {
      throw teardownFailure(body, teardownMs, toolName, reason!)
    }
    return { kind: "expired" }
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
    function expire() {
      if (!expired()) return
      const cleanup = stop(reason!)
      if (cleanup === undefined) settled()
      else void finishTimeout(cleanup).then(settled, failed)
    }
    if (scope.signal.aborted) expire()
    else scope.signal.addEventListener("abort", expire, { once: true })
    return () => scope.signal.removeEventListener("abort", expire)
  }

  return { signal: scope.signal, expired, read, watch, dispose, wait: timer.wait }
}
