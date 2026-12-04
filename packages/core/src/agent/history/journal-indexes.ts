import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { HistoryIndex } from '../../internal/rust-runtime/history.ts'
import { recordAssistantIds, trackAssistantIds } from './assistant-tool-ids.ts'
import type { HistoryEntry } from './types.ts'

interface TaskWindow {
  readonly index: HistoryIndex
  start: number
  end: number
}

interface Journal {
  readonly log: readonly HistoryEntry[]
  taskWindow?: TaskWindow | false
  terminalDisabled?: true
}

const journals = new WeakMap<object, Journal>()
const hasOwn = Object.hasOwn
const cloneForIndexing = globalThis.structuredClone
const historyIterator = Array.prototype[Symbol.iterator]
const freezeEntries = Object.freeze
let hostClones: WeakSet<object> | undefined
const SOURCE_CODES = new Map([['user', 1], ['agent-message', 2], ['a2a-message', 3]])
const ASSISTANT = 4
const UNKNOWN = 0
const UNANSWERED = 2
const INITIAL_TERMINAL_RANGE = 16
let sourceDecoder: TextDecoder | undefined

export function trackHistoryJournal(history: object, log: readonly HistoryEntry[]): void {
  trackAssistantIds(history)
  journals.set(history, { log })
}

export function usesRawHistorySnapshots(): boolean {
  return Array.prototype[Symbol.iterator] === historyIterator && Object.freeze === freezeEntries
}

export function cloneHistoryValue<T extends object>(value: T): T {
  const clone = globalThis.structuredClone
  const copied = clone(value)
  if (clone !== cloneForIndexing && typeof copied === 'object' && copied !== null) {
    (hostClones ??= new WeakSet()).add(copied)
  }
  return copied
}

export function excludeHostClone(history: object, clone: object): void {
  if (hostClones?.has(clone) !== true) return
  const journal = journals.get(history)
  if (journal !== undefined) disableTaskIndex(journal)
}

export function recordJournalAppend(history: object, entry: HistoryEntry, position: number): void {
  excludeHostClone(history, entry)
  recordAssistantIds(history, entry, position)
}

export function invalidateJournalRange(history: object): void {
  const journal = journals.get(history)
  if (journal?.taskWindow) delete journal.taskWindow
}

export function indexedTaskChange(history: object, cutoff: number): boolean | undefined {
  if (!Number.isInteger(cutoff) || cutoff < 0 || cutoff > 0xffff_ffff) return undefined
  const journal = journals.get(history)
  if (journal === undefined) return undefined
  if (cutoff >= journal.log.length) return false
  if (journal.taskWindow === false) return undefined
  try {
    return queryTaskChange(journal, cutoff)
  } catch {
    return disableTaskIndex(journal)
  }
}

export function indexedUnansweredInput(history: object): boolean | undefined {
  const journal = journals.get(history)
  if (journal === undefined || journal.terminalDisabled || journal.taskWindow === false
    || globalThis.structuredClone !== cloneForIndexing) return undefined
  // On a short cold journal the copy costs less than opening a persistent index.
  if (journal.taskWindow === undefined && journal.log.length < INITIAL_TERMINAL_RANGE * 2) return undefined
  try {
    return queryUnansweredInput(journal)
  } catch {
    return disableTaskIndex(journal)
  }
}

function queryTaskChange(journal: Journal, cutoff: number): boolean | undefined {
  if (globalThis.structuredClone !== cloneForIndexing) return undefined
  const window = journal.taskWindow || openTaskWindow(cutoff)
  if (window === undefined) return disableTaskIndex(journal)
  journal.taskWindow = window
  const end = journal.log.length
  const start = cutoff < window.start ? cutoff : window.end
  if (start === end) return window.index.taskChangedSince!(cutoff)
  const sources = captureSourceCodes(journal, start, end)
  if (sources === undefined) return disableTaskIndex(journal)
  const changed = window.index.recordUserInputRange!(start, sources, cutoff)
  window.start = Math.min(window.start, start)
  window.end = end
  return changed
}

function openTaskWindow(cutoff: number, terminal = false): TaskWindow | undefined {
  const Index = getPersistentRustRuntime()?.HistoryIndex
  if (Index?.prototype.recordUserInputRange === undefined || Index.prototype.taskChangedSince === undefined) return
  if (terminal && !hasTerminalQuery(Index.prototype)) return
  return { index: new Index(), start: cutoff, end: cutoff }
}

function hasTerminalQuery(index: HistoryIndex): boolean {
  return index.recordTerminalInputRange !== undefined && index.terminalInputState !== undefined
}

function queryUnansweredInput(journal: Journal): boolean | undefined {
  const end = journal.log.length
  const window = journal.taskWindow || openTaskWindow(end, true)
  if (window === undefined || !hasTerminalQuery(window.index)) {
    journal.terminalDisabled = true
    return undefined
  }
  journal.taskWindow = window
  let result = terminalTail(journal, window, end)
  let count = INITIAL_TERMINAL_RANGE
  while (result === UNKNOWN && window.start > 0) {
    const start = Math.max(0, window.start - count)
    result = recordTerminalRange(journal, window, start, window.start)
    count *= 4
  }
  return result === undefined || result === UNKNOWN ? undefined : result === UNANSWERED
}

function terminalTail(journal: Journal, window: TaskWindow, end: number): number | undefined {
  if (window.end < end) return recordTerminalRange(journal, window, window.end, end)
  return window.start === end ? UNKNOWN : window.index.terminalInputState!(window.start === 0)
}

function recordTerminalRange(journal: Journal, window: TaskWindow, start: number, end: number): number | undefined {
  const sources = captureSourceCodes(journal, start, end)
  if (sources === undefined) return disableTaskIndex(journal)
  if (journal.terminalDisabled) return undefined
  const earliest = Math.min(window.start, start)
  const result = window.index.recordTerminalInputRange!(start, sources, earliest === 0)
  window.start = earliest
  window.end = Math.max(window.end, end)
  return result
}

function disableTaskIndex(journal: Journal): undefined {
  const window = journal.taskWindow
  journal.taskWindow = false
  if (window) window.index.free?.()
  return undefined
}

function captureSourceCodes(journal: Journal, start: number, end: number): string | undefined {
  const sources = new Uint8Array(end - start)
  for (let position = start; position < end; position++) {
    const entry = journal.log[position]!
    const code = captureSourceCode(entry)
    if (code === undefined) return undefined
    // The terminal query compares stored sequences. A reentrant append can assign a duplicated sequence.
    if ((code === 1 || code === ASSISTANT) && (!hasOwn(entry, 'seq') || entry.seq !== position + 1)) {
      journal.terminalDisabled = true
    }
    sources[position - start] = code
  }
  sourceDecoder ??= new TextDecoder()
  return sourceDecoder.decode(sources)
}

function captureSourceCode(entry: HistoryEntry): number | undefined {
  // A cloned entry can still inherit a discriminator from a host prototype.
  if (!hasOwn(entry, 'event') || !hasOwn(entry.event, 'kind')) return undefined
  const event = entry.event
  if (event.kind === 'assistant') return ASSISTANT
  if (event.kind !== 'user') return 0
  if (!hasOwn(event, 'message') || !hasOwn(event.message, 'source')
    || !hasOwn(event.message.source, 'kind')) return undefined
  return SOURCE_CODES.get(event.message.source.kind) ?? 0
}
