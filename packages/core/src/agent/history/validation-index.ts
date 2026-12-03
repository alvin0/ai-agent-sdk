import { getPersistentRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'

export const COMPACTION = { start: 1, summary: 2, end: 3 } as const
export const COMPACTION_STATE = { missing: 1, duplicateStart: 2, duplicateSummary: 3, afterEnd: 4, duplicateEnd: 5 }
export const OUTCOME = { noSummary: 1, unexpectedError: 2, failedWithMetrics: 3 } as const
export const END_FACT = { completed: 1, hasError: 2, hasMetrics: 4 } as const

export interface HistoryAdmissionIndex {
  fork(): HistoryAdmissionIndex
  compactionGuard(id: string, action: number): number
  recordCompaction(id: string, action: number): void
  compactionOutcome(id: string, flags: number): number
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
  constructor(private readonly index: RustIndex) {}

  fork(): HistoryAdmissionIndex { return new RustHistoryIndex(this.index.fork()) }
  compactionGuard(id: string, action: number): number { return this.index.compactionGuard(utf16Units(id), action) }
  recordCompaction(id: string, action: number): void { this.index.recordCompaction(utf16Units(id), action) }
  compactionOutcome(id: string, flags: number): number { return this.index.compactionOutcome(utf16Units(id), flags) }

  firstInvisible(targets: readonly number[], skipHoles: boolean): number {
    return this.index.firstInvisible(Uint32Array.from(targets), skipHoles)
  }

  hasVisibleInRange(from: number, to: number): boolean { return this.index.hasVisibleInRange(from, to) }
  removeRange(from: number, to: number): void { this.index.removeRange(from, to) }
  removeTargets(targets: readonly number[]): void { this.index.removeTargets(Uint32Array.from(targets)) }
  recordMessage(seq: number): void { this.index.recordMessage(seq) }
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

  compactionOutcome(id: string, flags: number): number {
    if ((flags & END_FACT.completed) !== 0) {
      if (!this.compactions.get(id)?.summary) return OUTCOME.noSummary
      if ((flags & END_FACT.hasError) !== 0) return OUTCOME.unexpectedError
    } else if ((flags & END_FACT.hasMetrics) !== 0) return OUTCOME.failedWithMetrics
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
