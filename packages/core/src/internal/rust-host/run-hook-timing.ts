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

const host = { timedScope, settlesWithin, hookTeardown, hookExpired, StreamAbortError }
export function invokeTimedHook<T>(
  parent: AbortSignal, timing: HookTiming, invoke: (signal: AbortSignal) => T | PromiseLike<T>,
): Promise<T> {
  return toolFlow("timedHook", host, [parent, timing, invoke])
}
