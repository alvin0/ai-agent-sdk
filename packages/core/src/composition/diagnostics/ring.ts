import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { DiagnosticRingBudget } from '../../internal/rust-runtime/delivery-checkpoint.ts'
import type { ObservationEvent } from '../../observation/index.ts'
import { serializedEventBytes } from '../../observation/privacy.ts'
import { isPreparedEvent } from '../delivery/event.ts'
import { count, DeliveryDataError } from '../delivery/data.ts'
import { DIAGNOSTIC_LIMITS } from './config.ts'
import { saturatingCounterAdd } from '../common/counter.ts'

export interface DiagnosticRingOptions {
  readonly maxEvents?: number
  readonly maxBytes?: number
}

export interface DiagnosticRingSnapshot {
  readonly events: readonly ObservationEvent[]
  readonly retainedEvents: number
  readonly retainedBytes: number
  readonly evictedEvents: number
  readonly evictedBytes: number
}

/** Metadata-only support view. Eviction here never removes canonical accounting or exporter work. */
export class DiagnosticRing {
  private readonly budget: DiagnosticRingBudget
  private readonly events: ObservationEvent[] = []
  private cursor = 0

  constructor(options: DiagnosticRingOptions = {}) {
    try {
      const maxEvents = count(options.maxEvents ?? DIAGNOSTIC_LIMITS.events)
      const maxBytes = count(options.maxBytes ?? DIAGNOSTIC_LIMITS.bytes)
      const Budget = getPersistentRustRuntime()?.DiagnosticRingBudget ?? CompatibilityDiagnosticRingBudget
      this.budget = new Budget(maxEvents, maxBytes)
    } catch { throw new DeliveryDataError() }
  }

  /** False means the already-safe event cannot fit even in an empty ring. */
  record(event: ObservationEvent): boolean {
    if (!isPreparedEvent(event)) throw new DeliveryDataError()
    const evicted = this.budget.record(serializedEventBytes(event))
    if (evicted < 0) return false
    this.cursor += evicted
    if (this.cursor >= 256 && this.cursor * 2 >= this.events.length) {
      this.events.splice(0, this.cursor)
      this.cursor = 0
    }
    this.events.push(event)
    return true
  }

  snapshot(): DiagnosticRingSnapshot {
    const events = Object.freeze(this.events.slice(this.cursor))
    const [retainedBytes = 0, evictedEvents = 0, evictedBytes = 0] = this.budget.counters()
    return Object.freeze({ events, retainedEvents: events.length, retainedBytes, evictedEvents, evictedBytes })
  }
}

class CompatibilityDiagnosticRingBudget implements DiagnosticRingBudget {
  private readonly sizes: number[] = []
  private cursor = 0
  private retainedBytes = 0
  private evictedEvents = 0
  private evictedBytes = 0

  constructor(private readonly maxEvents: number, private readonly maxBytes: number) {
    if (maxEvents === 0 || maxEvents > DIAGNOSTIC_LIMITS.maxEvents
      || maxBytes === 0 || maxBytes > DIAGNOSTIC_LIMITS.maxBytes) throw new DeliveryDataError()
  }

  record(bytes: number): number {
    if (bytes > this.maxBytes) return -1
    let evicted = 0
    while (this.sizes.length - this.cursor >= this.maxEvents || this.retainedBytes + bytes > this.maxBytes) {
      const size = this.sizes[this.cursor]
      if (size === undefined) throw new DeliveryDataError()
      this.cursor++
      this.retainedBytes -= size
      this.evictedEvents = saturatingCounterAdd(this.evictedEvents, 1)
      this.evictedBytes = saturatingCounterAdd(this.evictedBytes, size)
      evicted++
    }
    if (this.cursor >= 256 && this.cursor * 2 >= this.sizes.length) {
      this.sizes.splice(0, this.cursor)
      this.cursor = 0
    }
    this.sizes.push(bytes)
    this.retainedBytes += bytes
    return evicted
  }

  counters(): Float64Array { return Float64Array.of(this.retainedBytes, this.evictedEvents, this.evictedBytes) }
}
