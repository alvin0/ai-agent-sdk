import { deepFreeze } from '../../primitives/index.ts'
import { getPersistentRustRuntime, requireRustRuntime } from '../../internal/rust-runtime/index.ts'
import { assistantIdHooks, trackAssistantIds } from './assistant-tool-ids.ts'
import { freezeClonedGraph } from '../../internal/rust-host/history-freeze.ts'
import type { HistoryEntry } from './types.ts'

export const historyJournalHooks = { deepFreeze, freezeClonedGraph, getPersistentRustRuntime, assistantIdHooks,
  trackAssistantIds,
  journals: new WeakMap(), hostClones: new WeakSet(), hasOwn: Object.hasOwn,
  cloneForIndexing: globalThis.structuredClone, historyIterator: Array.prototype[Symbol.iterator],
  historyMap: Array.prototype.map, historyPush: Array.prototype.push, freezeEntries: Object.freeze,
  objectKeys: Object.keys, objectIsFrozen: Object.isFrozen }

const journal = <T>(method: string, first?: unknown, second?: unknown, third?: unknown): T =>
  requireRustRuntime().coreJsGlue('historyJournal', [method, historyJournalHooks, first, second, third]) as T

export function trackHistoryJournal(history: object, log: readonly HistoryEntry[]): void {
  journal('track', history, log)
}
export function usesNativeHistoryClone(): boolean {
  return globalThis.structuredClone === historyJournalHooks.cloneForIndexing
}
export function freezeDetachedHistory<T extends object>(value: T): T { return journal('freeze', value) }
export function usesRawHistorySnapshots(): boolean { return journal('rawSnapshots') }
export function cloneHistoryValue<T extends object>(value: T): T {
  const clone = historyJournalHooks.cloneForIndexing
  return clone !== undefined && globalThis.structuredClone === clone ? clone(value) : journal('clone', value)
}
export function excludeHostClone(history: object, clone: object): void { journal('exclude', history, clone) }
export function invalidateJournalRange(history: object): void { journal('invalidate', history) }
export function indexedTaskChange(history: object, cutoff: number): boolean | undefined {
  return journal('task', history, cutoff)
}
export function indexedUnansweredInput(history: object): boolean | undefined { return journal('unanswered', history) }
