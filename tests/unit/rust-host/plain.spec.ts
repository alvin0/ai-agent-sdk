import { expect, it } from 'vitest'
import { snapshotPlain } from '../../../packages/core/src/internal/rust-host/plain.ts'

it('rejects nested accessors, hooks and proxies without invoking host code', () => {
  const effects: string[] = []
  const handler = { ownKeys() { effects.push('keys'); return [] },
    getPrototypeOf() { effects.push('prototype'); return null },
    has() { effects.push('has'); return false } }
  for (const item of [
    { get value() { effects.push('get'); return 1 } },
    { toJSON() { effects.push('serialize'); return 1 } },
    new Proxy({}, handler), new Proxy([], handler), Object.create({}),
  ]) expect(snapshotPlain({ nested: [item] })).toBeUndefined()
  expect(effects).toEqual([])
})

it('takes a fresh detached data snapshot or declines unsupported shapes', () => {
  const record = { nested: [1, 2] }
  const packet = snapshotPlain(record)
  record.nested[1] = 3
  if (packet !== undefined) {
    expect(JSON.parse(packet)).toEqual({ nested: [1, 2] })
    expect(snapshotPlain(record)).toBe('{"nested":[1,3]}')
  }
  for (const value of [[, 1], [null], { n: Infinity }, { n: -0 }, [record, record]])
    expect(snapshotPlain(value)).toBeUndefined()
  const loop: unknown[] = []
  loop.push(loop)
  expect(snapshotPlain(loop)).toBeUndefined()
})

it('projects nullable own scalar fields in the requested order without invoking live reads', () => {
  const names = ['id', 'parent', 'optional']
  const value = { parent: null, optional: undefined, id: 'a', extra: 7 }
  if (snapshotPlain({ id: 'a' }) !== undefined) {
    expect(snapshotPlain(value, names)).toBe('{"id":"a","parent":null}')
    value.id = 'b'
    expect(snapshotPlain(Object.freeze(value), names)).toBe('{"id":"b","parent":null}')
  }
  expect(snapshotPlain(value, ['constructor'])).toBeUndefined()
  const reads: string[] = []
  const live = { get id() { reads.push('id'); return 'a' } }
  expect(snapshotPlain(live, names)).toBeUndefined()
  expect(snapshotPlain(Object.create(live), names)).toBeUndefined()
  expect(snapshotPlain(new Proxy(value, { get(t, k) { reads.push(String(k)); return Reflect.get(t, k) } }), names)).toBeUndefined()
  expect(reads).toEqual([])
})
