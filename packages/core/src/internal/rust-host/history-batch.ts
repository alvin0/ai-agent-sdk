import { hostError, sessionDiagnostics } from './session-bindings.ts'
import { previousNodes, rememberNodes } from './history-freeze.ts'
import { appendSurface, messageKinds } from './history-window.ts'
import { serializedBytes } from '../../agent/history/config.ts'
import type { HistoryEntry } from '../../agent/history/types.ts'

import { utf16StringFromWords } from '../../primitives/utf16.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'
import type { HistorySurfaceNode } from '../../agent/history/project.ts'
import type { Message } from '../../message/index.ts'

const { getPrototypeOf, hasOwn, prototype } = Object
const { isArray } = Array
export const historyTextReader = { getPrototypeOf, hasOwn, isArray, readTextFields, readWindow }

/** Measure a snapshot in chunks. Rust checks each chunk against the limits. */
export function readHistorySizes(entries: readonly HistoryEntry[], chunk: number, check: (sizes: Uint8Array) => void): void {
  const sizes = new Float64Array(chunk)
  let count = 0
  const flush = () => { check(new Uint8Array(sizes.buffer, 0, count * 8)); count = 0 }
  for (const entry of entries) {
    let size: number
    try { size = serializedBytes(entry) } catch (error) { flush(); throw error }
    sizes[count++] = size
    if (count === chunk) flush()
  }
  if (count) flush()
}

/** Whether a large batch holds only detached appends without an assistant row. */
export function onlyAppends(rows: readonly HistoryEntry[], hostClones: WeakSet<object>): boolean {
  for (const row of rows) if (hostClones.has(row) || row.surfaceOp !== appendSurface || row.event.kind === assistant) return false
  return true
}

// Read one detached row in source order. Stop before reading through any
// unexpected descriptor or shape. Rust resumes validation at that exact row.
function plain(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  if (typeof value !== 'object' || !value || getPrototypeOf(value) !== prototype) return false
  for (const key of keys) if (!hasOwn(value, key)) return false
  return true
}

function readTextFields(entry: HistoryEntry) {
  if (!plain(entry, 'event', 'surfaceOp', 'seq') || entry.surfaceOp !== 'append') return
  const event = entry.event
  if (!plain(event, 'kind', 'message') || event.kind !== 'user') return
  const message = (entry.event as typeof event).message
  if (!plain(message, 'id', 'role', 'content', 'source') || typeof message.id !== 'string' || typeof message.role !== 'string') return
  const content = message.content
  if (!isArray(content) || !hasOwn(content, '0') || content.length !== 1) return
  const source = message.source
  if (!plain(source, 'kind') || source.kind !== 'user') return
  const block = message.content[0]
  if (!plain(block, 'type', 'text') || block.type !== 'text' || typeof block.text !== 'string' || 'phase' in block || 'annotations' in block) return
  return [entry.seq, message.id, message.role] as const
}

type Write = Pick<HistoryEntry, 'event'> & Partial<Pick<HistoryEntry, 'surfaceOp'>>
type AppendWindow = [writes: readonly Write[], events: readonly HistoryEntry['event'][], base: number,
  target: HistoryEntry[], limit: number, hooks: typeof import('../../agent/history/journal-indexes.ts').historyJournalHooks]

// Copy, measure and freeze one window of text rows in a single crossing. Stop
// at the first exceptional row and hand that exact candidate back to Rust,
// which validates the packet before any ID is published.
function readWindow(start: number, end: number, base: number, ids: Set<string>, source: readonly HistoryEntry[], append?: AppendWindow) {
  const rows: [number, string, string, boolean, number][] = []
  const reply: { candidate?: HistoryEntry; size?: number; detach?: typeof structuredClone; failure?: unknown } = {}
  try {
    for (let i = start; i < end; i++) {
      const seq = base + i + 1
      let entry = source?.[i]!, size = 0
      if (append) {
        const [writes, events, , , limit, hooks] = append
        const write = writes[i]!
        ;[entry, size] = measureHistoryCandidate(seq, events[i] ?? write.event, write.surfaceOp ?? appendSurface)
        if (size > limit) { reply.size = size; break }
        const detach = globalThis.structuredClone
        if (detach !== hooks.cloneForIndexing) { reply.candidate = entry; reply.detach = detach; break }
        ;[entry, size] = cloneAndMeasureHistoryCandidate(entry, detach)
        if (size > limit || Object.freeze !== hooks.freezeEntries) { reply.candidate = entry; reply.size = size; break }
      }
      const fields = readTextFields(entry)
      if (!fields || fields[0] !== seq) {
        if (append) { reply.candidate = entry; reply.size = size }
        break
      }
      rows.push([seq, fields[1], fields[2], ids.has(fields[1]), size])
      if (append) append[3].push(append[5].freezeClonedGraph(entry))
    }
  } catch (error) { reply.failure = error }
  return { ...reply, packet: JSON.stringify(rows), publish() { for (const row of rows) ids.add(row[1]) } }
}

export function measureHistoryCandidate(seq: number, event: HistoryEntry['event'], surfaceOp: HistoryEntry['surfaceOp']) {
  const entry = { seq, event, surfaceOp }
  return [entry, serializedBytes(entry)] as const
}

export function cloneAndMeasureHistoryCandidate(entry: HistoryEntry, detach: typeof structuredClone) {
  const detached = detach(entry)
  return [detached, serializedBytes(detached)] as const
}

export function readHistoryMessages(entries: readonly HistoryEntry[], messageKinds: readonly string[]): Message[] {
  const messages: Message[] = []
  for (const { event } of entries) {
    if (!messageKinds.includes(event.kind)) continue
    const message = (event as { message?: Message }).message
    if (message !== undefined) messages.push(message)
  }
  return messages
}

const finite = Number.isFinite
export { messageKinds }
const [user, assistant, result] = messageKinds

export function replayHistory(entries: readonly HistoryEntry[], surface: false): readonly Message[]
export function replayHistory(entries: readonly HistoryEntry[], surface: true): readonly HistorySurfaceNode[]
export function replayHistory(entries: readonly HistoryEntry[], surface: boolean): readonly (Message | HistorySurfaceNode)[] {
  // Replay rows carry a sequence, message flag, and operation. Replacements
  // add range bounds, then an optional sequence list with explicit termination.
  const words: number[] = []
  // Encode repeated [ordinal, 1, 0] triples as [first, 1, 3, count].
  // Rust accepts literal and counted rows in the same stream.
  let run = 0
  let sequences: number[] | undefined
  // Reserve pointer slots once for sized inputs. The iterator still determines
  // the row count, including for arrays with a custom iterator.
  const messages = new Array<Message | undefined>(Array.isArray(entries) ? Math.min(entries.length, 65536) : 0)
  let ordinal = 0
  for (const entry of entries) {
    const op = entry.surfaceOp
    const event = entry.event
    const kind = event.kind
    const message = kind === user || kind === assistant || kind === result
      ? event.message : undefined
    const seq = replayNumber(entry.seq)
    messages[ordinal++] = message
    const append = op === undefined || op === appendSurface
    if (seq === ordinal && append && message !== undefined) {
      if (++run === 256) {
        words.push(ordinal - 255, 1, 3, run)
        run = 0
      }
      continue
    }
    if (run) words.push(ordinal - run, 1, 3, run)
    run = 0
    if (seq !== ordinal) (sequences ??= [])[ordinal - 1] = seq
    words.push(seq, Number(message !== undefined))
    if (append) {
      words.push(0)
      continue
    }
    const { from, to, targets } = op
    words.push(targets === undefined ? 1 : 2, replayNumber(from), replayNumber(to))
    if (targets !== undefined) {
      const selected = targets.filter(value => value !== undefined)
      for (let i = 0; i < selected.length; i++) words.push(1, replayNumber(selected[i]))
      words.push(0)
    }
  }
  if (run) words.push(ordinal - run + 1, 1, 3, run)
  const runtime = requireRustRuntime()
  const indexes = runtime.projectHistoryReplayText
    ? runtime.projectHistoryReplayText(replayPacket(words))
    : runtime.projectHistoryReplay?.(new Float64Array(words))
  if (indexes === undefined) throw hostError(sessionDiagnostics().missingReplay)
  // Native replies carry a one- or two-unit width. WASM returns u32s.
  const text = typeof indexes === 'string'
  const width = text ? indexes.charCodeAt(0) : 1
  if (width !== 1 && width !== 2) throw hostError(sessionDiagnostics().width)
  const length = text ? (indexes.length - 1) / width : indexes.length
  const prior = surface ? previousNodes(entries) : undefined
  const output = new Array<Message | HistorySurfaceNode>(length)
  let cursor = 1
  for (let offset = 0; offset < length; offset++) {
    const index = text ? indexes.charCodeAt(cursor++) + (width === 2 ? indexes.charCodeAt(cursor++) * 65536 : 0) : indexes[offset]!
    const message = messages[index]
    if (message === undefined) throw hostError(sessionDiagnostics().slot)
    if (!surface) { output[offset] = message; continue }
    const seq = sequences?.[index] ?? index + 1
    const node = prior && offset < prior.length ? prior[offset] : undefined
    output[offset] = node?.message === message && Object.is(node.seq, seq) ? node : Object.freeze({ seq, message })
  }
  if (surface && !prior) rememberNodes(entries, output as HistorySurfaceNode[])
  return Object.freeze(output)
}

// A full f64 packet always has 4n UTF-16 units. Short integral packets
// use one unit per word and a suffix outside that length class.
function replayPacket(words: number[]): string {
  if (words.length <= 16382 && words.every(smallWord)) {
    if (words.length % 4 === 3) words.push(0, 65534)
    else words.push(65535)
    return String.fromCharCode(...words)
  }
  return utf16StringFromWords(new Uint16Array(new Float64Array(words).buffer))
}

function smallWord(word: number): boolean {
  return Number.isInteger(word) && word >= 0 && word <= 65535
}

function replayNumber(value: unknown): number {
  if (typeof value === 'number' && finite(value)) return value
  throw hostError(sessionDiagnostics().number)
}
