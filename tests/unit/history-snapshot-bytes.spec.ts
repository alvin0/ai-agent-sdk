import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { History, type HistoryEntry, type HistorySnapshot } from '../../packages/core/src/agent/history/history.ts'
import { sharedRunHistory } from '../../packages/core/src/internal/rust-host/run-history-handle.ts'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'

// Recorded with 65bdc1d after session.run attached mixedRows(1) and before
// its first scheduled drive. Never canonicalize the three public packets.
const fixture = readFileSync(new URL('./fixtures/history-mixed-65bdc1d.json', import.meta.url), 'utf8')
const [snapshot, entries] = JSON.parse(fixture) as [HistorySnapshot, HistoryEntry[], unknown]
function attach(history: History) {
  const { RunHistoryHandle } = requireRustRuntime() as unknown as {
    RunHistoryHandle: Parameters<typeof sharedRunHistory>[1]
  }
  const journal = sharedRunHistory(history, RunHistoryHandle)
  if (!journal) throw Error('Expected shared journal')
  return journal
}
function check(history: History) {
  const actual = [history.snapshot(), history.entries(), history.surface()]
  expect(JSON.stringify(actual)).toBe(fixture)
  expect(actual.every(Object.isFrozen)).toBe(true)
}

it('preserves the TS bytes for detached, attached, expanded and restored mixed histories', () => {
  const h = new History()
  for (const { event } of entries) h.append(event)
  const saved = h.entries()
  expect(h.entries()).toBe(saved)
  const journal = attach(h)
  check(h)
  // Request actual bodies instead of just the visible index to force promotion.
  expect(JSON.stringify(JSON.parse(journal.historyView('{"after":0,"surface":false}')).rows)).toBe(JSON.stringify(entries))
  check(h)
  const restored = History.fromSnapshot(snapshot)
  attach(restored)
  check(restored)
  expect(JSON.stringify(saved)).toBe(JSON.stringify(entries))
})

it('keeps returned prefixes stable across append, fallback, and attached batch admission', () => {
  const h = new History()
  const empty = h.entries()
  h.append(entries[0]!.event)
  const first = h.entries()
  h.append(entries[1]!.event)
  expect(h.entries()[0]).toBe(first[0])
  expect(empty).toEqual([])
  expect(first).toHaveLength(1)
  expect(Object.isFrozen(first)).toBe(true)
  attach(h)
  h.appendBatch(entries.slice(2).map(({ event }) => ({ event })))
  check(h)
  const fallback = new History()
  fallback.append(entries[0]!.event)
  const prefix = fallback.entries()
  fallback.appendBatch(entries.slice(1).map(({ event }) => ({ event })))
  expect(prefix).toHaveLength(1)
  check(fallback)
})

it('preserves caller key order inside nonstandard block and replacement layouts', () => {
  const h = new History()
  const event = { message: { content: [{ text: 'a\ud800', meta: { z: 1, a: 2 }, type: 'text' }],
    source: { kind: 'user' }, role: 'user', id: 'first' }, kind: 'user' } as unknown as HistoryEntry['event']
  h.append(event)
  attach(h)
  const op = { targets: [1], to: 1, from: 1, op: 'replace' } as const
  h.append(entries[0]!.event, op)
  const expected = [{ seq: 1, event, surfaceOp: 'append' }, { seq: 2, event: entries[0]!.event, surfaceOp: op }]
  expect(JSON.stringify(h.snapshot().entries)).toBe(JSON.stringify(expected))
  expect(JSON.stringify(h.entries())).toBe(JSON.stringify(expected))
})

it('preserves all 96 compact text orders across attachment and typed promotion', () => {
  function permutations(keys: string[]): string[][] {
    return keys.length === 0 ? [[]] : keys.flatMap(key =>
      permutations(keys.filter(other => other !== key)).map(rest => [key, ...rest]))
  }
  const history = new History()
  const expected: HistoryEntry[] = []
  for (const keys of permutations(['id', 'role', 'source', 'content'])) {
    for (const textFirst of [true, false]) {
      for (const messageFirst of [true, false]) {
        const seq = expected.length + 1
        const text = seq % 3 ? 'text\n"\\🌳' : '\ud800'
        const block = textFirst ? { text, type: 'text' } : { type: 'text', text }
        const fields: Record<string, unknown> = {
          id: 'item\n' + seq, role: 'user', source: { kind: 'user' }, content: [block],
        }
        const message = Object.fromEntries(keys.map(key => [key, fields[key]]))
        const event = (messageFirst ? { message, kind: 'user' } : { kind: 'user', message }) as unknown as HistoryEntry['event']
        history.append(event)
        expected.push({ seq, event, surfaceOp: 'append' })
      }
    }
  }
  const journal = attach(history)
  const bytes = JSON.stringify({ version: 1, entries: expected })
  expect(JSON.stringify(history.snapshot())).toBe(bytes)
  journal.historyView('{"after":0,"surface":false}')
  expect(JSON.stringify(history.snapshot())).toBe(bytes)
})

it('keeps explicit empty result context and nested extension order after promotion', () => {
  const history = new History()
  const rows = entries.map(row => {
    const { event } = row
    if (event.kind !== 'tool-result') return row
    const result = { additionalContext: [], ...event.result, meta: { z: [{ y: 1, a: null }], a: {} } }
    return { ...row, event: { ...event, result } }
  })
  for (const { event } of rows) history.append(event)
  const journal = attach(history)
  journal.historyView('{"after":0,"surface":false}')
  expect(JSON.stringify(history.snapshot().entries)).toBe(JSON.stringify(rows))
})

it('reads getters once on clone fallback and invalidates the cache only on success', () => {
  const history = new History()
  const empty = history.entries()
  let reads = 0
  const event = entries[0]!.event
  if (event.kind !== 'user') throw Error('Expected user fixture')
  const bad = new Proxy(event.message, {})
  expect(() => history.append({ kind: 'user', message: bad })).toThrow()
  expect(history.entries()).toBe(empty)
  const extra = { get value() { reads++; return 'stored' } }
  history.append({ ...event, message: Object.assign({}, event.message, { extra }) })
  expect(reads).toBe(1)
  expect(history.entries()).not.toBe(empty)
  expect(empty).toHaveLength(0)
})
