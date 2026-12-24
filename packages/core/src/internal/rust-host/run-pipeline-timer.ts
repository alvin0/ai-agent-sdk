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
  const state = { milliseconds, parent, toolName, teardownMs, body, executionTeardown, bodyTeardown,
    activeTimer, deferred, runAbortScope, timer: undefined as ReturnType<typeof activeTimer> | undefined, disarm, race,
    finishTimeout, fire: () => toolFlow("timerFire", state) }
  function disarm() { state.timer!.dispose() }
  const { signal, timer } = toolFlow<{ signal: AbortSignal; timer: ReturnType<typeof activeTimer> }>("timerOpen", state)
  async function race(pending: Promise<unknown>, hold: unknown, wake: Promise<unknown>) {
    const settled = pending.then(value => ({ kind: "value", value }), error => ({ kind: "error", error }))
    return toolFlow("timerRace", state, await Promise.race([settled, wake]), { pending, hold })
  }
  async function finishTimeout(cleanup: Promise<unknown>) {
    return toolFlow("timerFinish", state, await waitForSettlement(cleanup, teardownMs))
  }
  return {
    signal, wait: timer.wait, expired: () => toolFlow<boolean>("timerCheck", state),
    read<T>(invoke: (signal: AbortSignal) => T | Promise<T>,
      hold?: (reason: unknown) => Promise<unknown> | undefined): Result<T> | Promise<Result<T>> {
      return toolFlow("timerRead", state, invoke, hold)
    },
    watch(stop: (reason: Error) => Promise<unknown> | undefined, settled: () => void,
      failed: (error: unknown) => void) {
      const expire = () => toolFlow<void>("timerWatch", state, { stop, settled, failed })
      toolFlow("timerArm", signal, expire)
      return () => signal.removeEventListener("abort", expire)
    },
    dispose() { toolFlow("timerDispose", state) },
  }
}
