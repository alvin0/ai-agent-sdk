import { getPersistentRustRuntime, type CompactionState } from '../../internal/rust-runtime/index.ts'
import { PRESSURE_BACKOFF_STEPS } from './compaction-checkpoint.ts'

export function createCompactionState(): CompactionState {
  const Rust = getPersistentRustRuntime()?.CompactionState
  return Rust === undefined ? new CompatibilityCompactionState() : new Rust()
}

class CompatibilityCompactionState implements CompactionState {
  private overflowTurn = -1
  private overflowRetries = 0
  private recoveringOverflow = false
  private pressureCooldown = 0

  consumePressureCooldown(): boolean {
    if (this.pressureCooldown > 0) {
      this.pressureCooldown--
      return true
    }
    return false
  }

  beginPressure(): void {
    if (!this.recoveringOverflow) this.overflowRetries = 0
    this.recoveringOverflow = false
  }

  setPressureBackoff(steps: number): void {
    this.pressureCooldown = steps
  }

  finishPressure(estimated: number, threshold: number): void {
    if (estimated >= threshold) this.pressureCooldown = Math.max(this.pressureCooldown, PRESSURE_BACKOFF_STEPS)
  }

  failPressure(): void {
    this.pressureCooldown = 2
  }

  isOverflowTurn(turn: number): boolean {
    return this.overflowTurn === turn
  }

  resetOverflowTurn(turn: number): void {
    this.overflowTurn = turn
    this.overflowRetries = 0
  }

  allowOverflow(limit: number): boolean {
    return !(this.overflowRetries >= limit)
  }

  completeOverflow(): void {
    this.overflowRetries++
    this.recoveringOverflow = true
  }
}
