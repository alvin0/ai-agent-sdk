import { getPersistentRustRuntime, getRustRuntime } from '../../internal/rust-runtime/index.ts'

export function settlementReportBudget(messageByteLimit: number, reports: number): number {
  return getRustRuntime()?.managedSettlementBudget?.(messageByteLimit, reports) ?? Math.max(256,
    Math.min(8192, Math.floor((Math.min(48 * 1024, messageByteLimit) - 1024) / reports) - 256))
}

export function progressTimerDelay(interval: number, elapsed: number, maxDuration: number): number {
  return getRustRuntime()?.teamProgressDelay?.(interval, elapsed, maxDuration)
    ?? Math.max(0, Math.min(interval, maxDuration - elapsed))
}

export function progressRetry(limit: number) {
  const Rust = getPersistentRustRuntime()?.TeamProgressRetry
  if (Rust !== undefined) return new Rust(limit)
  let failures = 0
  return {
    failed() { return ++failures >= limit },
    delivered() { failures = 0 },
  }
}
