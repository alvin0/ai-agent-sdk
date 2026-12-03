import { getPersistentRustRuntime, getRustRuntime, type TeamWakeState } from '../../internal/rust-runtime/index.ts'

export function createTeamWakeState(): TeamWakeState {
  const Rust = getPersistentRustRuntime()?.TeamWakeState
  return Rust === undefined ? new CompatibilityWakeState() : new Rust()
}

class CompatibilityWakeState implements TeamWakeState {
  private requestedSeq = 0
  private consumedSeq = 0

  request(sequence: number, hasTask: boolean): boolean {
    this.requestedSeq = Math.max(this.requestedSeq, sequence)
    return !hasTask
  }

  requested(): number { return this.requestedSeq }
  pending(): boolean { return this.consumedSeq < this.requestedSeq }
  consume(through: number): void { this.consumedSeq = through }
  cancelRemaining(alreadyReported: boolean): boolean {
    this.consume(this.requestedSeq)
    return !alreadyReported
  }

  confirmIdle(observed: number): boolean {
    return this.consumedSeq >= this.requestedSeq && observed === this.requestedSeq
  }
}

export const ProgressPhase = { configure: 0, expiry: 1, settlement: 2 } as const
export const ProgressReportAction = { stalled: 1, deliver: 2 } as const

export function progressDecision(phase: number, facts: readonly (() => boolean)[]): number {
  const runtime = getRustRuntime()
  if (runtime?.teamProgressDecision !== undefined) return runtime.teamProgressDecision(phase, fact => facts[fact]!())
  return facts.findIndex(read => read()) + 1
}

export function progressReportAction(busy: boolean, elapsed: number, stallThreshold: number): number {
  const rustAction = getRustRuntime()?.teamProgressReportAction?.(busy, elapsed, stallThreshold)
  if (rustAction !== undefined) return rustAction
  if (elapsed >= stallThreshold) return ProgressReportAction.stalled
  return busy ? ProgressReportAction.deliver : 0
}

export function progressStopBlocks(reason: string): boolean {
  return getRustRuntime()?.teamProgressStopBlocks?.(reason)
    ?? ['host', 'delivery-failed', 'aborted', 'steered', 'max-duration', 'max-reports', 'closed'].includes(reason)
}
