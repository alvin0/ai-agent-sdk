import { serializedBytes } from '../../agent/history/config.ts'
import type { HistorySurfaceNode } from '../../agent/history/project.ts'
import type { HistoryEntry } from '../../agent/history/types.ts'
import type { Message } from '../../message/index.ts'
import { requireAgentRuntime } from './agent-policy.ts'
import { previousNodes, rememberNodes } from './history-freeze.ts'
import { appendSurface, assistantKind, messageKinds } from './history-window.ts'

const { getPrototypeOf, hasOwn, prototype } = Object
const { isArray } = Array
const { isFinite } = Number
const [user, assistant, result] = messageKinds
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
  for (const row of rows) if (hostClones.has(row) || row.surfaceOp !== appendSurface || row.event.kind === assistantKind) return false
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

/** Read live rows once, in property order. Stop at the first number Rust will
 * refuse, so that no later property or row is observed. The numbers cross as
 * bytes in one call, because a history can have thousands of rows. Leading
 * messages in plain order cross as a count. */
export function replayHistory(entries: readonly HistoryEntry[], surface: false): readonly Message[]
export function replayHistory(entries: readonly HistoryEntry[], surface: true): readonly HistorySurfaceNode[]
export function replayHistory(entries: readonly HistoryEntry[], surface: boolean): readonly unknown[] {
  const words: number[] = [], sequences: number[] = [], messages: (Message | undefined)[] = []
  let prefix = 0
  const put = (value: number) => {
    const valid = isFinite(value)
    words.push(valid ? value : NaN)
    return valid
  }
  for (const entry of entries) {
    const op = entry.surfaceOp
    const event = entry.event
    const kind = event.kind
    const message = kind === user || kind === assistant || kind === result ? event.message : undefined
    const seq = entry.seq
    sequences.push(seq)
    messages.push(message)
    const append = op === undefined || op === appendSurface
    if (append && message !== undefined && words.length === 0 && seq === prefix + 1) { prefix++; continue }
    if (!put(seq)) break
    words.push(message === undefined ? 0 : 1)
    if (append) { words.push(0); continue }
    const { from, to, targets } = op
    words.push(targets === undefined ? 1 : 2)
    if (!put(from) || !put(to)) break
    if (targets === undefined) continue
    const selected = targets.filter(value => value !== undefined)
    let index = 0
    while (index < selected.length && words.push(1) && put(selected[index]!)) index++
    if (index < selected.length) break
    words.push(0)
  }
  const reply = requireAgentRuntime().coreJsGlue('historyHost', ['replay', new Uint8Array(new Float64Array(words).buffer), prefix]) as Uint8Array
  const prior = surface ? previousNodes(entries) : undefined
  const visible: unknown[] = []
  for (const index of new Uint32Array(reply.buffer, reply.byteOffset, reply.byteLength / 4)) {
    const seq = sequences[index], message = messages[index]
    if (!surface) { visible.push(message); continue }
    const node = prior?.[visible.length]
    visible.push(node && node.message === message && Object.is(node.seq, seq) ? node : Object.freeze({ seq, message }))
  }
  if (surface && !prior) rememberNodes(entries, visible as HistorySurfaceNode[])
  return Object.freeze(visible)
}
