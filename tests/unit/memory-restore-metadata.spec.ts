import { describe, expect, it, vi } from 'vitest'
import { AgentMemory } from '@alvin0/ai-agent-sdk-core/agent'

const firstTime = '2026-08-31T00:00:00.000Z'
const laterTime = '2026-09-01T00:00:00.000Z'
const row = { id: 'same', kind: 'fact' as const, content: 'ok', createdAt: firstTime, updatedAt: firstTime }

describe('agent memory snapshot metadata read on restore', () => {
  it('parses each timestamp once for a stable valid row', () => {
    const parse = vi.spyOn(Date, 'parse')
    const reads: PropertyKey[] = []
    const reflected = new Proxy(row, {
      get(target, key, receiver) { reads.push(key); return Reflect.get(target, key, receiver) },
    })
    try {
      const memory = AgentMemory.fromSnapshot({ version: 1, items: [reflected] })
      expect(memory.items()).toEqual([row])
      expect(parse.mock.calls).toEqual([[firstTime], [firstTime]])
      expect(reads).toEqual([
        'id', 'id', 'id', 'id', 'id', 'kind', 'content', 'content', 'createdAt', 'updatedAt',
        'id', 'content', 'kind', 'createdAt', 'updatedAt',
      ])
    } finally { parse.mockRestore() }
  })

  it.each(['createdAt', 'updatedAt'] as const)('rejects an invalid selected %s without further getter reads', field => {
    let reads = 0
    const changing = {
      ...row,
      get [field]() { return ++reads === 1 ? firstTime : 'x'.repeat(65) },
    }
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [changing] }))
      .toThrow(new TypeError('agent memory timestamps must be bounded ISO date strings'))
    expect(reads).toBe(2)
  })

  it('keeps changed valid metadata and validates only the changed timestamp again', () => {
    let kindReads = 0
    let timeReads = 0
    const changing = {
      ...row,
      get kind(): 'fact' | 'decision' { return ++kindReads === 1 ? 'fact' : 'decision' },
      get updatedAt() { return ++timeReads === 1 ? firstTime : laterTime },
    }
    const parse = vi.spyOn(Date, 'parse')
    try {
      const memory = AgentMemory.fromSnapshot({ version: 1, items: [changing] })
      expect(memory.items()).toEqual([{ ...row, kind: 'decision', updatedAt: laterTime }])
      expect(parse.mock.calls).toEqual([[firstTime], [firstTime], [laterTime]])
      expect([kindReads, timeReads]).toEqual([2, 2])
    } finally { parse.mockRestore() }
  })

  it('rejects an invalid selected kind without further getter reads', () => {
    let reads = 0
    const changing = { ...row, get kind(): 'fact' { return ++reads === 1 ? 'fact' : 'unknown' as unknown as 'fact' } }
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [changing] }))
      .toThrow(new TypeError("unsupported agent memory kind 'unknown'"))
    expect(reads).toBe(2)
  })

  it('stops at the first invalid timestamp before duplicate checks or the next timestamp getter', () => {
    let reads = 0
    const invalid = {
      ...row,
      createdAt: 'invalid',
      get updatedAt(): string { reads++; throw new Error('later timestamp getter') },
    }
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [row, invalid] }))
      .toThrow(new TypeError('agent memory timestamps must be bounded ISO date strings'))
    expect(reads).toBe(0)
  })

  it.each([
    { key: 'id', acceptedReads: 5, selected: 'invalid id',
      message: 'agent memory id must be non-empty, at most 256 characters, and contain no whitespace' },
    { key: 'content', acceptedReads: 2, selected: ' ', message: 'agent memory content must be a non-empty string' },
  ])('rejects invalid selected $key without extra getter reads', ({ key, acceptedReads, selected, message }) => {
    let reads = 0
    const initial = key === 'id' ? row.id : row.content
    const changing = {
      ...row,
      get [key]() { return ++reads <= acceptedReads ? initial : selected },
    }
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [changing] })).toThrow(new TypeError(message))
    expect(reads).toBe(acceptedReads + 1)
  })

  it('preserves valid changed id and content through a snapshot round trip', () => {
    let idReads = 0
    let contentReads = 0
    const changing = {
      ...row,
      get id() { return ++idReads <= 5 ? row.id : 'memory-0025' },
      get content() { return ++contentReads <= 2 ? row.content : 'changed' },
    }
    const memory = AgentMemory.fromSnapshot({ version: 1, items: [changing] })
    expect([idReads, contentReads]).toEqual([6, 3])
    expect(memory.items()).toEqual([{ ...row, id: 'memory-0025', content: 'changed' }])
    expect(AgentMemory.fromSnapshot(memory.snapshot()).remember({ kind: 'fact', content: 'next' }).id)
      .toBe('memory-26')
  })

  it('checks attribution against the record that was actually stored', () => {
    let reads = 0
    const changing = {
      ...row,
      id: 'original-objective',
      get kind(): 'objective' | 'fact' { return ++reads <= 2 ? 'objective' : 'fact' },
    }
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [changing], explicitOriginalObjective: true }))
      .toThrow(new TypeError('explicitOriginalObjective requires an original-objective memory item'))
    expect(reads).toBe(3)
  })
})
