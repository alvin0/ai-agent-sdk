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
export function readHistorySizes(entries: readonly HistoryEntry[], chunk: number,
  check: (sizes: Uint8Array) => void): void {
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
  for (const row of rows) if (hostClones.has(row) || row.surfaceOp !== appendSurface
    || row.event.kind === assistantKind) return false
  return true
}

// Read one detached row in source order. Stop before reading through any
// unexpected descriptor or shape. Rust resumes validation at that exact row.
function plain(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  if (typeof value !== 'object' || !value || getPrototypeOf(value) !== prototype) return false
  for (const key of keys) if (!hasOwn(value, key)) return false
  return true
}

const single = (content: unknown) => isArray(content) && hasOwn(content, '0') && content.length === 1

function textBlock(block: unknown): boolean {
  return plain(block, 'type', 'text') && block['type'] === 'text' && typeof block['text'] === 'string'
    && !('phase' in block) && !('annotations' in block)
}

const userSource = (source: unknown) => plain(source, 'kind') && source['kind'] === 'user'
const userText = (message: Record<string, unknown>) => single(message['content']) && userSource(message['source'])
  && textBlock((message['content'] as readonly unknown[])[0])

function readTextFields(entry: HistoryEntry) {
  if (!plain(entry, 'event', 'surfaceOp', 'seq') || entry.surfaceOp !== 'append') return
  const event = entry.event
  if (!plain(event, 'kind', 'message') || event.kind !== 'user') return
  const message = (entry.event as typeof event).message
  if (!plain(message, 'id', 'role', 'content', 'source') || typeof message.id !== 'string'
    || typeof message.role !== 'string') return
  if (!userText(message)) return
  return [entry.seq, message.id, message.role] as const
}

type Write = Pick<HistoryEntry, 'event'> & Partial<Pick<HistoryEntry, 'surfaceOp'>>
type AppendWindow = [writes: readonly Write[], events: readonly HistoryEntry['event'][], base: number,
  target: HistoryEntry[], limit: number,
  hooks: typeof import('../../agent/history/journal-indexes.ts').historyJournalHooks]

type Reply = { candidate?: HistoryEntry; size?: number; detach?: typeof structuredClone; failure?: unknown }

type Row = { entry: HistoryEntry; size: number }

/** Copy and measure a candidate into `row`. False when Rust has to look at it. */
function detachCandidate([writes, events, , , limit, hooks]: AppendWindow, index: number, seq: number, row: Row,
  reply: Reply): boolean {
  const write = writes[index]!
  ;[row.entry, row.size] = measureHistoryCandidate(seq, events[index] ?? write.event, write.surfaceOp ?? appendSurface)
  if (row.size > limit) { reply.size = row.size; return false }
  const detach = globalThis.structuredClone
  if (detach !== hooks.cloneForIndexing) { reply.candidate = row.entry; reply.detach = detach; return false }
  ;[row.entry, row.size] = cloneAndMeasureHistoryCandidate(row.entry, detach)
  if (row.size <= limit && Object.freeze === hooks.freezeEntries) return true
  reply.candidate = row.entry
  reply.size = row.size
  return false
}

// Copy, measure and freeze one window of text rows in a single crossing. Stop
// at the first exceptional row and hand that exact candidate back to Rust,
// which validates the packet before any ID is published.
function readWindow(start: number, end: number, base: number, ids: Set<string>, source: readonly HistoryEntry[],
  append?: AppendWindow) {
  const rows: [number, string, string, boolean, number][] = []
  const reply: Reply = {}
  const row = { size: 0 } as Row
  try {
    for (let i = start; i < end; i++) {
      const seq = base + i + 1
      row.entry = source?.[i]!
      if (append && !detachCandidate(append, i, seq, row, reply)) break
      const fields = readTextFields(row.entry)
      if (!fields || fields[0] !== seq) {
        if (append) { reply.candidate = row.entry; reply.size = row.size }
        break
      }
      rows.push([seq, fields[1], fields[2], ids.has(fields[1]), row.size])
      if (append) append[3].push(append[5].freezeClonedGraph(row.entry))
    }
  } catch (error) { reply.failure = error }
  return { ...reply, packet: JSON.stringify(rows), publish() { for (const row of rows) ids.add(row[1]) } }
}

export function measureHistoryCandidate(seq: number, event: HistoryEntry['event'],
  surfaceOp: HistoryEntry['surfaceOp']) {
  const entry = { seq, event, surfaceOp }
  return [entry, serializedBytes(entry)] as const
}

export function cloneAndMeasureHistoryCandidate(entry: HistoryEntry, detach: typeof structuredClone) {
  const detached = detach(entry)
  return [detached, serializedBytes(detached)] as const
}

type Operation = Exclude<HistoryEntry['surfaceOp'], undefined | typeof appendSurface>
type Words = { values: number[]; put(value: number): boolean }

function numberWords(): Words {
  const values: number[] = []
  return { values, put(value) {
    const valid = isFinite(value)
    values.push(valid ? value : NaN)
    return valid
  } }
}

function putOperation({ from, to, targets }: Operation, { values, put }: Words): boolean {
  values.push(targets === undefined ? 1 : 2)
  if (!put(from) || !put(to)) return false
  if (targets === undefined) return true
  const selected = targets.filter(value => value !== undefined)
  for (let index = 0; index < selected.length; index++) {
    values.push(1)
    if (!put(selected[index]!)) return false
  }
  values.push(0)
  return true
}

function messageOf(event: HistoryEntry['event']): Message | undefined {
  const kind = event.kind
  return kind === user || kind === assistant || kind === result ? event.message : undefined
}

const appends = (op: HistoryEntry['surfaceOp']): op is Exclude<HistoryEntry['surfaceOp'], Operation> =>
  op === undefined || op === appendSurface

function countTo(last: number): number[] {
  const values: number[] = []
  while (values.length < last) values.push(values.length + 1)
  return values
}

function putRow(op: HistoryEntry['surfaceOp'], seq: number, message: Message | undefined, words: Words): boolean {
  if (!words.put(seq)) return false
  words.values.push(message === undefined ? 0 : 1)
  if (!appends(op)) return putOperation(op, words)
  words.values.push(0)
  return true
}

/** Read live rows once, in property order. Stop at the first number Rust will
 * refuse, so that no later property or row is observed. The numbers cross as
 * bytes in one call, because a history can have thousands of rows. Leading
 * messages in plain order cross as a count. */
function readRows(entries: readonly HistoryEntry[]) {
  const words = numberWords(), messages: (Message | undefined)[] = []
  // Rows that are numbered from one need no list of their numbers.
  let sequences: number[] | undefined
  let prefix = 0
  for (const entry of entries) {
    const op = entry.surfaceOp
    const message = messageOf(entry.event)
    const seq = entry.seq
    if (seq !== messages.length + 1) sequences ??= countTo(messages.length)
    sequences?.push(seq)
    messages.push(message)
    const plain = appends(op) && message !== undefined && seq === prefix + 1
    if (plain && words.values.length === 0) prefix++
    else if (!putRow(op, seq, message, words)) break
  }
  return { values: words.values, sequences, messages, prefix }
}

export function replayHistory(entries: readonly HistoryEntry[], surface: false): readonly Message[]
export function replayHistory(entries: readonly HistoryEntry[], surface: true): readonly HistorySurfaceNode[]
export function replayHistory(entries: readonly HistoryEntry[], surface: boolean): readonly unknown[] {
  const { values, sequences, messages, prefix } = readRows(entries)
  const reply = requireAgentRuntime().coreJsGlue('historyHost',
    ['replay', new Uint8Array(new Float64Array(values).buffer), prefix]) as Uint8Array
  const visible = new Uint32Array(reply.buffer, reply.byteOffset, reply.byteLength / 4)
  if (surface) return surfaceNodes(entries, visible, sequences, messages)
  const shown: unknown[] = []
  for (const index of visible) shown.push(messages[index])
  return Object.freeze(shown)
}

/** An unchanged row keeps its node from the last projection. */
function surfaceNodes(entries: readonly HistoryEntry[], visible: Uint32Array, sequences: readonly number[] | undefined,
  messages: readonly (Message | undefined)[]): readonly HistorySurfaceNode[] {
  const prior = previousNodes(entries)
  const nodes: HistorySurfaceNode[] = []
  for (const index of visible) {
    const seq = sequences ? sequences[index] : index + 1, message = messages[index], node = prior?.[nodes.length]
    const same = node && node.message === message && Object.is(node.seq, seq)
    nodes.push(same ? node : Object.freeze({ seq, message }) as HistorySurfaceNode)
  }
  if (!prior) rememberNodes(entries, nodes)
  return Object.freeze(nodes)
}
