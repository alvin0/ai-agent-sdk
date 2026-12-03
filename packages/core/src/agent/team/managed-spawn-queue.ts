import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { ManagedSpawnOrder } from '../../internal/rust-runtime/managed-team.ts'

/** A FIFO backlog with no worker/session allocation and exactly-once cancellation. */
export class ManagedSpawnQueue<T extends { queued: boolean; controller: AbortController }> {
  private readonly entries = new Map<number, { prepared: T; start(): Promise<unknown> }>()
  private readonly order: ManagedSpawnOrder

  constructor(private readonly signal: AbortSignal, private readonly free: () => number) {
    const Rust = getPersistentRustRuntime()?.ManagedSpawnOrder
    this.order = Rust === undefined ? new CompatibilitySpawnOrder() : new Rust()
  }

  get size(): number { return this.entries.size }

  drain(): void {
    while (!this.signal.aborted && this.entries.size > 0) {
      const id = this.order.shift(this.free())
      if (id < 0) return
      const entry = this.entries.get(id)!
      this.entries.delete(id)
      entry.prepared.queued = false
      void entry.start()
    }
  }

  enqueue(prepared: T, signal: AbortSignal, start: () => Promise<unknown>, cancelled: () => void): void {
    const cancel = () => {
      if (!this.order.cancel(id)) return
      this.entries.delete(id)
      cleanup()
      cancelled()
    }
    const signals = [signal, this.signal, prepared.controller.signal]
    const cleanup = () => { for (const signal of signals) signal.removeEventListener('abort', cancel) }
    const id = this.order.enqueue()
    this.entries.set(id, { prepared, start: () => { cleanup(); return start() } })
    for (const signal of signals) signal.addEventListener('abort', cancel, { once: true })
    if (signals.some(signal => signal.aborted)) cancel()
  }
}

class CompatibilitySpawnOrder implements ManagedSpawnOrder {
  private sequence = 0
  private readonly ids = new Set<number>()

  enqueue(): number {
    const id = ++this.sequence
    this.ids.add(id)
    return id
  }

  cancel(id: number): boolean { return this.ids.delete(id) }

  shift(free: number): number {
    if (!(free > 0)) return -1
    const id = this.ids.values().next().value ?? 0
    if (id > 0) this.ids.delete(id)
    return id
  }
}
