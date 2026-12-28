import { toolFlow } from "./tool-host-contract.ts"
export { invokeTimedHook } from "./run-callbacks.ts"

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
