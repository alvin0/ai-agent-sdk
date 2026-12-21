import { settlesWithin } from "./run-host-executor.ts"
import { hookTeardown, hookExpired } from "./run-settlement.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { timedScope } from "./run-abort-scope.ts"

export interface HookTiming {
  id: number
  name: string
  timeoutMs?: number
  teardownMs: number
}

interface Options { hookTimeoutMs?: number | "auto" | undefined; hookTeardownTimeoutMs?: number | undefined }

export function hookTiming(options: Options) {
  const { hookTimeoutMs, hookTeardownTimeoutMs } = options
  if (hookTimeoutMs === undefined && hookTeardownTimeoutMs === undefined) return undefined
  return { timeoutMs: hookTimeoutMs === "auto" ? undefined : hookTimeoutMs, teardownMs: hookTeardownTimeoutMs }
}

export async function invokeTimedHook<T>(
  parent: AbortSignal, timing: HookTiming, invoke: (signal: AbortSignal) => T | PromiseLike<T>,
): Promise<T> {
  const timeoutReason = new DOMException("The operation was aborted due to timeout", "TimeoutError")
  const deadline = timedScope(parent, timing.timeoutMs, timeoutReason)
  try {
    const cancellation = deadline.cancellation(() => "cancelled" as const)
    const result = Promise.allSettled([invoke(deadline.signal)] as const)
    const reply = await Promise.race([cancellation, result])
    if (reply !== "cancelled" && !deadline.signal.aborted) {
      if (reply[0].status === "rejected") throw reply[0].reason
      return reply[0].value
    }
    const settled = await settlesWithin(result, timing.teardownMs > 2_147_483_647 ? 1 : timing.teardownMs)
    const cause = new StreamAbortError(deadline.signal.reason)
    if (!settled) {
      throw hookTeardown(timing.teardownMs, timing.name, cause)
    }
    if (parent.aborted) throw cause
    throw hookExpired(timing.timeoutMs, timing.name, cause)
  } finally {
    deadline.close()
  }
}
