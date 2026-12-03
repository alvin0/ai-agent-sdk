import { getPersistentRustRuntime, type DeliveryQueueBudget } from './index.ts'

export const ADMISSION = Object.freeze({ fits: 0, full: 1, evictVerbose: 2, evictNormal: 3 })

interface DeliveryBudgetLimits {
  readonly maxEvents: number
  readonly maxBytes: number
  readonly maxBatchEvents: number
  readonly maxBatchBytes: number
}

export function createDeliveryQueueBudget(limits: DeliveryBudgetLimits): DeliveryQueueBudget {
  const Budget = getPersistentRustRuntime()?.DeliveryQueueBudget
  return Budget === undefined ? new TypeScriptDeliveryBudget(limits)
    : new Budget(limits.maxEvents, limits.maxBytes, limits.maxBatchEvents, limits.maxBatchBytes)
}

class TypeScriptDeliveryBudget implements DeliveryQueueBudget {
  private count = 0
  private bytes = 0
  private protectedCount = 0
  private protectedBytes = 0

  constructor(private readonly limits: DeliveryBudgetLimits) {}

  get queuedBytes(): number { return this.bytes }

  batchFits(bytes: number, envelope: number): boolean { return envelope + bytes <= this.limits.maxBatchBytes }

  admission(bytes: number, hasVerbose: boolean, hasNormal: boolean): number {
    if (this.count < this.limits.maxEvents && this.bytes + bytes <= this.limits.maxBytes) return ADMISSION.fits
    if (hasVerbose) return ADMISSION.evictVerbose
    return hasNormal ? ADMISSION.evictNormal : ADMISSION.full
  }

  add(bytes: number): void {
    this.recordRetained(bytes)
  }

  recordRetained(bytes: number): void {
    this.count++
    this.bytes += bytes
  }

  remove(bytes: number, wasProtected: boolean): void {
    if (wasProtected) this.unprotect(bytes)
    this.count--
    this.bytes -= bytes
  }

  protect(bytes: number): void {
    this.protectedCount++
    this.protectedBytes += bytes
  }

  unprotect(bytes: number): void {
    this.protectedCount--
    this.protectedBytes -= bytes
  }

  hasBatchBacklog(): boolean {
    return this.count - this.protectedCount >= this.limits.maxBatchEvents
      || this.bytes - this.protectedBytes >= this.limits.maxBatchBytes
  }

  hasNoBacklog(): boolean { return this.count === this.protectedCount }

  underPressure(fraction: number): boolean {
    return this.count >= this.limits.maxEvents * fraction || this.bytes >= this.limits.maxBytes * fraction
  }
}
