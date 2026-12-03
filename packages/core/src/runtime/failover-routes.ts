import { getPersistentRustRuntime } from '../internal/rust-runtime/index.ts'

interface Routes {
  order(now: number): readonly number[] | Uint32Array
  generation(index: number): number
  succeed(index: number, generation: number): void
  trip(index: number, now: number, milliseconds: number): number
}

/** Used by runtimes that cannot instantiate either binary binding. */
class CompatibilityRoutes implements Routes {
  private readonly until: number[]
  private readonly trips: number[]

  constructor(count: number) {
    this.until = Array<number>(count).fill(0)
    this.trips = Array<number>(count).fill(0)
  }

  order(now: number): number[] {
    const indexes = this.until.map((_, index) => index)
    const ready = indexes.filter(index => this.until[index]! <= now)
    const cooling = indexes.filter(index => this.until[index]! > now)
      .sort((left, right) => this.until[left]! - this.until[right]!)
    return [...ready, ...cooling]
  }

  generation(index: number): number { return this.trips[index]! }

  succeed(index: number, generation: number): void {
    if (this.trips[index] === generation) this.until[index] = 0
  }

  trip(index: number, now: number, milliseconds: number): number {
    const delay = Number.isFinite(milliseconds) ? Math.min(Math.max(milliseconds, 0), 86_400_000) : 0
    this.until[index] = Math.max(this.until[index]!, now + delay)
    this.trips[index]!++
    return delay
  }
}

export function createFailoverRoutes(count: number): Routes {
  const runtime = getPersistentRustRuntime()
  return runtime ? new runtime.FailoverRoutes(count) : new CompatibilityRoutes(count)
}
