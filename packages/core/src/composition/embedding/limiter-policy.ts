import { getRustRuntime, type EmbeddingLimiter } from '../../internal/rust-runtime/index.ts'

export const Phase = {
  PullGate: 0,
  WorkerAbort: 1,
  LockedAbort: 2,
  NextAbort: 3,
  IteratorDone: 4,
  DispatchGate: 5,
  RecordFailure: 6,
} as const

export const Finish = { Exhausted: 0, Aborted: 1, Failed: 2 } as const

class CompatibilityLimiter implements EmbeddingLimiter {
  started = 0
  private aborted = false
  private exhausted = false
  private failed = false

  step(phase: number, observed: boolean): boolean {
    switch (phase) {
      case Phase.PullGate: return !this.failed && !this.exhausted
      case Phase.WorkerAbort: return this.checkAbort(observed)
      case Phase.LockedAbort: return !observed
      case Phase.NextAbort: return this.checkAbort(observed) && !this.failed
      case Phase.IteratorDone: return this.observeDone(observed)
      case Phase.DispatchGate: return !this.failed
      case Phase.RecordFailure: return this.recordFailure()
      default: throw new Error(`Unknown embedding limiter phase: ${phase}`)
    }
  }

  private checkAbort(aborted: boolean): boolean {
    this.aborted ||= aborted
    return !aborted
  }

  private observeDone(done: boolean): boolean {
    this.exhausted ||= done
    return !done
  }

  private recordFailure(): boolean {
    if (this.failed) return false
    this.failed = true
    return true
  }

  dispatch(aborted: boolean): number {
    return this.checkAbort(aborted) ? this.started++ : -1
  }

  finish(): number {
    if (this.failed) return Finish.Failed
    return this.aborted || !this.exhausted ? Finish.Aborted : Finish.Exhausted
  }
}

export function createLimiter(): EmbeddingLimiter {
  const runtime = getRustRuntime()
  return runtime === undefined ? new CompatibilityLimiter() : new runtime.EmbeddingLimiter()
}
