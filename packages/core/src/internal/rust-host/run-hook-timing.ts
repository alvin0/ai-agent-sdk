import { toolContract } from "./tool-host-contract.ts"
export { invokeTimedHook } from "./run-callbacks.ts"

export interface HookTiming {
  id: number
  name: string
  timeoutMs?: number
  teardownMs: number
}

interface Options { hookTimeoutMs?: number | "auto" | undefined; hookTeardownTimeoutMs?: number | undefined }

export function hookTiming(options: Options) {
  const { hookTimeoutMs, hookTeardownTimeoutMs } = options
  const automatic = toolContract().hookTimeout.automatic
  return { timeoutMs: hookTimeoutMs === automatic ? undefined : hookTimeoutMs, teardownMs: hookTeardownTimeoutMs }
}
