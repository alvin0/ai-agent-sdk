import { timeoutValue } from "../../platform/config.ts"
export function waitDeadline(options: { timeoutMs?: number } | undefined) {
  const timeout = options?.timeoutMs
  return timeout === undefined ? undefined : timeoutValue(timeout)
}
