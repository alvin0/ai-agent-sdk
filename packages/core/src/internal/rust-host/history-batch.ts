import { hostError, sessionDiagnostics } from './session-bindings.ts'
import { previousNodes, rememberNodes } from './history-freeze.ts'
import { appendSurface, messageKinds, textCapture } from './history-window.ts'
import { serializedBytes } from '../../agent/history/config.ts'
import type { HistoryEntry } from '../../agent/history/types.ts'

import { utf16StringFromWords } from '../../primitives/utf16.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'
import type { HistorySurfaceNode } from '../../agent/history/project.ts'
import type { Message } from '../../message/index.ts'

const getPrototypeOf = Object.getPrototypeOf
const hasOwn = Object.hasOwn
const isArray = Array.isArray

export function readHistorySizes(
  entries: readonly HistoryEntry[], chunkSize: number, check: (sizes: Uint8Array) => void,
): void {
  const sizes = new Float64Array(chunkSize)
  let count = 0
  const flush = () => { check(new Uint8Array(sizes.buffer, 0, count * Float64Array.BYTES_PER_ELEMENT)); count = 0 }
  for (const entry of entries) {
    let size: number
    try { size = serializedBytes(entry) } catch (error) {
      flush()
      throw error
    }
    sizes[count++] = size
    if (count === chunkSize) flush()
  }
  if (count !== 0) flush()
}

export function historyTextReader(): typeof readTextFields | undefined {
  return Object.getPrototypeOf === getPrototypeOf && Object.hasOwn === hasOwn && Array.isArray === isArray && !('toJSON' in Array.prototype)
    ? readTextFields : undefined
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
  for (const entry of entries) {
    const event = entry.event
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

// Compile the field lists once. A mismatch stops speculative capture and
// returns the original reference to Rust's ordinary validator.
type Row = Record<string, unknown>
type Selector = {
  prototype?: 'Object'; array?: boolean; own: readonly string[]
  values?: Row; types?: Record<string, string>; absent?: readonly string[]
}
const prototypes = { Object: Object.prototype }
function reader(selector: Selector) {
  const prototype = selector.prototype && prototypes[selector.prototype]
  const values = Object.entries(selector.values ?? {})
  const types = Object.entries(selector.types ?? {})
  const absent = selector.absent ?? []
  return (input: unknown): input is Row => {
    if (typeof input !== 'object' || input === null) return false
    if (prototype && getPrototypeOf(input) !== prototype) return false
    if (selector.array && !isArray(input)) return false
    const row = input as Row
    for (const key of selector.own) if (!hasOwn(row, key)) return false
    for (const [key, value] of values) if (row[key] !== value) return false
    for (const [key, type] of types) if (typeof row[key] !== type) return false
    for (const key of absent) if (key in row) return false
    return true
  }
}
const entryShape = reader(textCapture.entry), eventShape = reader(textCapture.event)
const messageShape = reader(textCapture.message), contentShape = reader(textCapture.content)
const sourceShape = reader(textCapture.source), blockShape = reader(textCapture.block)

function readTextFields(entry: unknown) {
  if (!entryShape(entry) || !eventShape(entry.event)) return
  const message = entry.event.message
  if (!messageShape(message) || !contentShape(message.content) ||
      !sourceShape(message.source) || !blockShape(message.content[0])) return
  return [entry.seq as number, message.id as string, message.role as string] as const
}

// A detached row can be read without replaying user getters. Stop at the
// first exceptional shape and retain that exact candidate for Rust to resume.
type Write = Pick<HistoryEntry, 'event'> & Partial<Pick<HistoryEntry, 'surfaceOp'>>
type AppendWindow = [writes: readonly Write[], events: readonly HistoryEntry['event'][], base: number,
  target: HistoryEntry[], limit: number, hooks: typeof import('../../agent/history/journal-indexes.ts').historyJournalHooks]

readTextFields.window = function readHistoryWindow(
  start: number, end: number, bytes: Uint8Array, ids: Set<string>,
  source: readonly HistoryEntry[] | undefined, append: AppendWindow | undefined,
) {
  const span = bytes.byteOffset % 8 ? new Uint8Array(bytes) : bytes
  const ordinals = new Float64Array(span.buffer, span.byteOffset, span.byteLength / 8)
  const facts: [number, string, string, boolean, number][] = []
  const result: { candidate?: HistoryEntry; size?: number; detach?: typeof structuredClone; failure?: unknown } = {}
  try {
    for (let i = start; i < end; i++) {
      let entry: HistoryEntry | undefined
      let size = 0
      const seq = ordinals[i - start]!
      if (append) {
        const [writes, events, , , limit, hooks] = append
        const write = writes[i]!
        const event = events[i] ?? write.event
        const surface = write.surfaceOp ?? appendSurface
        const measured = measureHistoryCandidate(seq, event, surface)
        if (measured[1] > limit) { result.size = measured[1]; break }
        const detach = globalThis.structuredClone
        if (detach !== hooks.cloneForIndexing) { result.candidate = measured[0]; result.detach = detach; break }
        ;[entry, size] = cloneAndMeasureHistoryCandidate(measured[0], detach)
        if (size > limit || Object.freeze !== hooks.freezeEntries) { result.candidate = entry; result.size = size; break }
      } else entry = source![i]
      const fields = readTextFields(entry)
      if (!fields || fields[0] !== seq) {
        if (append) { result.candidate = entry!; result.size = size }
        break
      }
      const [, id, role] = fields
      facts.push([seq, id, role, ids.has(id), size])
      if (append) append[3].push(append[5].freezeClonedGraph(entry!))
    }
  } catch (error) { result.failure = error }
  return { ...result, packet: JSON.stringify(facts), publish() {
    const sequences = new Uint32Array(facts.length)
    for (const [index, row] of facts.entries()) {
      ids.add(row[1])
      sequences[index] = row[0]
    }
    return new Uint8Array(sequences.buffer)
  } }
}
