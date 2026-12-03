import {
  getPersistentRustRuntime, type RuntimeLifecycle, type RustRuntime,
} from '../../internal/rust-runtime/index.ts'
import { CompatibilityLeaseState } from '../../internal/rust-runtime/lease-state.ts'

const runtimeStatuses = ['active', 'closing', 'closed'] as const
export const quiescenceDecisions = { wait: 0, settled: 1, callerAbort: 2 } as const
export const finishCloseDecisions = { notQuiesced: 0, transitioned: 1, alreadyClosed: 2 } as const

export function runtimeStatus(lifecycle: RuntimeLifecycle): typeof runtimeStatuses[number] {
  return runtimeStatuses[lifecycle.status()] ?? 'closed'
}

class CompatibilityLifecycle implements RuntimeLifecycle {
  private phase = 0
  private quiesced = false

  status(): number { return this.phase }
  startClose(): void { this.phase = 1 }
  completeQuiescence(): void { this.quiesced = true }

  quiescenceDecision(callerAborted: boolean, allSettled: boolean): number {
    if (this.phase !== 1) return quiescenceDecisions.wait
    if (callerAborted) return quiescenceDecisions.callerAbort
    return allSettled ? quiescenceDecisions.settled : quiescenceDecisions.wait
  }

  finishClose(): number {
    if (this.phase === 2) return finishCloseDecisions.alreadyClosed
    if (!this.quiesced) return finishCloseDecisions.notQuiesced
    this.phase = 2
    return finishCloseDecisions.transitioned
  }
}

type LifecycleBindings = Pick<RustRuntime, 'RuntimeLifecycle' | 'RuntimeLeaseState'>

const compatibility: LifecycleBindings = {
  RuntimeLifecycle: CompatibilityLifecycle, RuntimeLeaseState: CompatibilityLeaseState,
}

export function runtimeLifecycleBindings(): LifecycleBindings {
  return getPersistentRustRuntime() ?? compatibility
}
