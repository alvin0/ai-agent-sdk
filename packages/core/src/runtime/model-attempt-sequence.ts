import { getPersistentRustRuntime, type ModelAttemptSequence } from '../internal/rust-runtime/index.ts'

export function createModelAttemptSequence(): ModelAttemptSequence {
  const Binding = getPersistentRustRuntime()?.ModelAttemptSequence
  return Binding === undefined ? new CompatibilitySequence() : new Binding()
}

class CompatibilitySequence implements ModelAttemptSequence {
  private nextAttempt = 1

  reserve(): number { return this.nextAttempt++ }

  usageTarget(openAttempts: number, soleOpenNumber: number): number {
    if (openAttempts > 1 || this.nextAttempt === 1) return 0
    return openAttempts === 1 ? soleOpenNumber : this.nextAttempt - 1
  }
}
