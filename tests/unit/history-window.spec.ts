import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'

function writes() {
  const message = createTextMessage('text')
  return Array.from({ length: 1026 }, (_, i) => ({
    event: { kind: 'user' as const, message: { ...message, id: `row-${i}` as typeof message.id } },
  }))
}

it.each([511, 512, 1024])('rejects duplicate row %i without committing its prefix', index => {
  const history = new History()
  const rows = writes()
  rows[index]!.event.message.id = rows[0]!.event.message.id
  expect(() => history.appendBatch(rows)).toThrow(/duplicate message id/)
  expect(history.entries()).toHaveLength(0)
  expect(history.append(rows[0]!.event).seq).toBe(1)
})

it('restores mixed windows with distinct UTF-16 IDs and replays the replacement once', () => {
  const rows = writes()
  const history = new History()
  const a = rows[510]!.event.message
  const b = rows[512]!.event.message
  a.id = '\ud800' as typeof a.id
  b.id = '\ud801' as typeof b.id
  const mixed = rows.map((row, i) => i === 511
    ? { ...row, surfaceOp: { op: 'replace' as const, from: 1, to: 2 } } : row)
  const entries = history.appendBatch(mixed)
  expect(Object.isFrozen(entries[512]!.event)).toBe(true)
  const restored = History.fromSnapshot(history.snapshot())
  expect(restored.messages().map(m => m.id)).toEqual(history.messages().map(m => m.id))
  expect(() => restored.append(rows[512]!.event)).toThrow(/duplicate message id/)
})

it('stops capture on a throwing surface getter at the window boundary', () => {
  const rows = writes()
  const history = new History()
  const visits: number[] = []
  for (const index of [511, 512, 513]) {
    Object.defineProperty(rows[index], 'surfaceOp', { get() {
      visits.push(index)
      if (index === 512) throw new Error('capture stopped')
      return undefined
    } })
  }
  expect(() => history.appendBatch(rows)).toThrow('capture stopped')
  expect(visits).toEqual([511, 512])
  expect(history.entries()).toHaveLength(0)
})

it('stops before a later surface read when the original exceeds the entry limit', () => {
  const rows = writes()
  const history = new History({ maxEntries: 2048, maxEntryBytes: 1024, maxBytes: 4_194_304 })
  const oversized = rows[510]!.event
  oversized.message = { ...createTextMessage('x'.repeat(4096)), id: oversized.message.id }
  let visited = false
  Object.defineProperty(rows[511], 'surfaceOp', { get() { visited = true } })
  expect(() => history.appendBatch(rows)).toThrow()
  expect(visited).toBe(false)
  expect(history.entries()).toHaveLength(0)
})
