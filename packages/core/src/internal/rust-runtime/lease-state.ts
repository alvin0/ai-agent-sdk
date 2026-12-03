import { getPersistentRustRuntime, type RuntimeLeaseState } from './index.ts'

export class CompatibilityLeaseState implements RuntimeLeaseState {
  private state: 'open' | 'sealed' | 'settled' = 'open'

  isOpen(): boolean { return this.state === 'open' }
  isSettled(): boolean { return this.state === 'settled' }

  seal(): boolean {
    if (!this.isOpen()) return false
    this.state = 'sealed'
    return true
  }

  settle(): boolean {
    if (this.isSettled()) return false
    this.state = 'settled'
    return true
  }

  completeIfOpen(): boolean {
    if (!this.isOpen()) return false
    this.state = 'settled'
    return true
  }
}

export function createRuntimeLeaseState(): RuntimeLeaseState {
  const Lease = getPersistentRustRuntime()?.RuntimeLeaseState ?? CompatibilityLeaseState
  return new Lease()
}
