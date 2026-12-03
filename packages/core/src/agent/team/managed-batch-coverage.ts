import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { ManagedBatchState } from '../../internal/rust-runtime/managed-team.ts'

/** Compact per-item accountability, independent of result delivery and text truncation. */
export interface BatchCoverage {
  completed: number
  failed: string[]
  pending: string[]
  deficit: string[]
}

const ITEM_STATUS = { assigned: 0, queued: 1, running: 2, completed: 3, failed: 4, cancelled: 5 } as const
type ItemStatus = keyof typeof ITEM_STATUS

export class ManagedBatchCoverage {
  private readonly items = new Map<string, {
    id: string; slot: number; settled: Promise<void>; resolve(): void
  }>()
  private readonly state: ManagedBatchState

  constructor() {
    const Rust = getPersistentRustRuntime()?.ManagedBatchState
    this.state = Rust === undefined ? new CompatibilityBatchState() : new Rust()
  }

  assign(targets: readonly string[], ids: readonly (string | undefined)[]): void {
    targets.forEach((target, index) => {
      const slot = this.items.get(target)?.slot ?? this.items.size
      let resolve!: () => void
      const settled = new Promise<void>(done => { resolve = done })
      this.items.set(target, { id: ids[index] ?? target, slot, settled, resolve })
      this.state.assign(slot)
    })
  }

  update(target: string, status: ItemStatus, usable = false): void {
    const item = this.items.get(target)!
    if (this.state.update(item.slot, ITEM_STATUS[status], usable)) item.resolve()
  }

  wait(target: string): Promise<void> { return this.items.get(target)!.settled }
  async settled(): Promise<void> { await Promise.all([...this.items.values()].map(item => item.settled)) }

  view(): BatchCoverage {
    const plan = this.state.view()
    const ids = Array.from(this.items.values(), item => item.id)
    const failedEnd = 3 + plan[1]!
    const pendingEnd = failedEnd + plan[2]!
    const names = (start: number, end?: number) => Array.from(plan.subarray(start, end), slot => ids[slot]!)
    return {
      completed: plan[0]!,
      failed: names(3, failedEnd),
      pending: names(failedEnd, pendingEnd),
      deficit: names(pendingEnd),
    }
  }
}

class CompatibilityBatchState implements ManagedBatchState {
  private readonly items: { status: number; usable: boolean }[] = []

  assign(slot: number): void { this.items[slot] = { status: ITEM_STATUS.assigned, usable: false } }

  update(slot: number, status: number, usable: boolean): boolean {
    const item = this.items[slot]!
    if (terminal(item.status)) return false
    item.status = status
    item.usable = usable
    return terminal(status)
  }

  view(): Uint32Array {
    let completed = 0
    const failed: number[] = []
    const pending: number[] = []
    const deficit: number[] = []
    for (const [slot, { status, usable }] of this.items.entries()) {
      if (status === ITEM_STATUS.completed && usable) completed += 1
      if (status === ITEM_STATUS.failed) failed.push(slot)
      if (!terminal(status)) pending.push(slot)
      else if (!usable) deficit.push(slot)
    }
    return Uint32Array.from([completed, failed.length, pending.length, ...failed, ...pending, ...deficit])
  }
}

function terminal(status: number): boolean {
  return status >= ITEM_STATUS.completed && status <= ITEM_STATUS.cancelled
}
