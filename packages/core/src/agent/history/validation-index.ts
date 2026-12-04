import { getPersistentRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'

export const COMPACTION = { start: 1, summary: 2, end: 3 } as const
const COMPACTION_STEP = { recordStart: 4, recordSummary: 5, finish: 6 } as const
export const COMPACTION_STATE = { missing: 1, duplicateStart: 2, duplicateSummary: 3, afterEnd: 4, duplicateEnd: 5 }
export const OUTCOME = { noSummary: 1, unexpectedError: 2, failedWithMetrics: 3 } as const
export const END_FACT = { completed: 1, hasError: 2, hasMetrics: 4 } as const

export interface HistoryAdmissionIndex {
  fork(): HistoryAdmissionIndex
  compactionGuard(id: string, action: number): number
  recordCompaction(id: string, action: number): void
  finishCompaction(id: string, flags: number): number
  firstInvisible(targets: readonly number[], skipHoles: boolean): number
  hasVisibleInRange(from: number, to: number): boolean
  removeRange(from: number, to: number): void
  removeTargets(targets: readonly number[]): void
  recordMessage(seq: number): void
  free?(): void
}

type RustIndex = InstanceType<RustRuntime['HistoryIndex']>

export function createHistoryAdmissionIndex(): HistoryAdmissionIndex {
  const Rust = getPersistentRustRuntime()?.HistoryIndex
  return Rust === undefined ? new CompatibilityIndex() : new RustHistoryIndex(new Rust())
}

class RustHistoryIndex implements HistoryAdmissionIndex {
  private pending: Uint32Array | undefined
  private pendingCount = 0
  private compactionKey: { id: string; units: Uint16Array } | undefined

  constructor(
    private readonly index: RustIndex,
    private readonly handles = index.compactionStep === undefined ? undefined : new Map<string, number>(),
  ) {}

  fork(): HistoryAdmissionIndex {
    this.flush()
    return new RustHistoryIndex(this.index.fork(), this.handles === undefined ? undefined : new Map(this.handles))
  }

  compactionGuard(id: string, action: number): number {
    if (this.handles === undefined) return this.index.compactionGuard(this.key(id), action)
    return this.index.compactionStep!(this.handles.get(id) ?? this.handles.size, action, 0)
  }

  recordCompaction(id: string, action: number): void {
    if (this.handles === undefined) return this.index.recordCompaction(this.key(id), action)
    const known = this.handles.get(id)
    const step = action === COMPACTION.start ? COMPACTION_STEP.recordStart : COMPACTION_STEP.recordSummary
    this.index.compactionStep!(known ?? this.handles.size, step, 0)
    if (known === undefined && action === COMPACTION.start) this.handles.set(id, this.handles.size)
  }

  finishCompaction(id: string, flags: number): number {
    if (this.handles !== undefined) {
      return this.index.compactionStep!(this.handles.get(id) ?? this.handles.size, COMPACTION_STEP.finish, flags)
    }
    const key = this.key(id)
    const outcome = this.index.compactionOutcome(key, flags)
    if (outcome === 0) this.index.recordCompaction(key, COMPACTION.end)
    return outcome
  }

  private key(id: string): Uint16Array {
    if (this.compactionKey?.id !== id) this.compactionKey = { id, units: utf16Units(id) }
    return this.compactionKey.units
  }

  firstInvisible(targets: readonly number[], skipHoles: boolean): number {
    this.flush()
    return this.index.firstInvisible(Uint32Array.from(targets), skipHoles)
  }

  hasVisibleInRange(from: number, to: number): boolean {
    this.flush()
    return this.index.hasVisibleInRange(from, to)
  }

  removeRange(from: number, to: number): void {
    this.flush()
    this.index.removeRange(from, to)
  }

  removeTargets(targets: readonly number[]): void {
    this.flush()
    this.index.removeTargets(Uint32Array.from(targets))
  }

  recordMessage(seq: number): void {
    if (this.index.recordMessages === undefined) return this.index.recordMessage(seq)
    const pending = this.pending ??= new Uint32Array(128)
    pending[this.pendingCount++] = seq
    if (this.pendingCount === pending.length) this.flush()
  }

  private flush(): void {
    const pending = this.pending
    if (pending === undefined || this.pendingCount === 0) return
    if (this.pendingCount === 1) {
      this.index.recordMessage(pending[0]!)
    } else if (this.pendingCount <= 3 && this.index.recordMessageTriple !== undefined) {
      this.index.recordMessageTriple(pending[0]!, pending[1]!, this.pendingCount === 3 ? pending[2]! : 0)
    } else if (this.pendingCount <= 4) {
      for (let offset = 0; offset < this.pendingCount; offset++) this.index.recordMessage(pending[offset]!)
    } else {
      this.index.recordMessages!(pending.subarray(0, this.pendingCount))
    }
    this.pendingCount = 0
  }

  free(): void { this.index.free?.() }
}

interface CompactionState {
  summary: boolean
  end: boolean
}

class CompatibilityIndex implements HistoryAdmissionIndex {
  constructor(
    private readonly compactions = new Map<string, CompactionState>(),
    private readonly visible = new Set<number>(),
  ) {}

  fork(): HistoryAdmissionIndex {
    return new CompatibilityIndex(
      new Map([...this.compactions].map(([id, state]) => [id, { ...state }])),
      new Set(this.visible),
    )
  }

  compactionGuard(id: string, action: number): number {
    const state = this.compactions.get(id)
    if (action === COMPACTION.start) return state === undefined ? 0 : COMPACTION_STATE.duplicateStart
    if (state === undefined) return COMPACTION_STATE.missing
    if (action === COMPACTION.summary) {
      if (state.summary) return COMPACTION_STATE.duplicateSummary
      if (state.end) return COMPACTION_STATE.afterEnd
    }
    if (action === COMPACTION.end && state.end) return COMPACTION_STATE.duplicateEnd
    return 0
  }

  recordCompaction(id: string, action: number): void {
    if (action === COMPACTION.start) {
      this.compactions.set(id, { summary: false, end: false })
      return
    }
    const state = this.compactions.get(id)!
    if (action === COMPACTION.summary) state.summary = true
    else state.end = true
  }

  finishCompaction(id: string, flags: number): number {
    if ((flags & END_FACT.completed) !== 0) {
      if (!this.compactions.get(id)?.summary) return OUTCOME.noSummary
      if ((flags & END_FACT.hasError) !== 0) return OUTCOME.unexpectedError
    } else if ((flags & END_FACT.hasMetrics) !== 0) return OUTCOME.failedWithMetrics
    this.recordCompaction(id, COMPACTION.end)
    return 0
  }

  firstInvisible(targets: readonly number[], skipHoles: boolean): number {
    let index = 0
    for (const target of targets) {
      if ((!skipHoles || target !== undefined) && !this.visible.has(target)) return index
      index++
    }
    return -1
  }

  hasVisibleInRange(from: number, to: number): boolean {
    for (const seq of this.visible) { if (seq >= from && seq <= to) return true }
    return false
  }

  removeRange(from: number, to: number): void {
    for (const seq of this.visible) { if (seq >= from && seq <= to) this.visible.delete(seq) }
  }

  removeTargets(targets: readonly number[]): void {
    for (const target of targets) this.visible.delete(target)
  }

  recordMessage(seq: number): void { this.visible.add(seq) }
}
