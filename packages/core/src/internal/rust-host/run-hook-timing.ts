import { toolFlow } from "./tool-host-contract.ts"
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
  return toolFlow<{ timeoutMs: number | undefined; teardownMs: number | undefined } | undefined>("hookTiming", options)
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
    const state = { deadline, timing, parent, hookTeardown, hookExpired, StreamAbortError }
    const step = toolFlow<{ done: true; value: T } | { done: false; timeout: number }>("hookResult", state, reply)
    if (step.done) return step.value
    return toolFlow("hookExpired", state, await settlesWithin(result, step.timeout))
  } finally { deadline.close() }
}
