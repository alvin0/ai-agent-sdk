import { describe, expect, it } from 'vitest'
import { AgentMemory } from '@alvin0/ai-agent-sdk-core/agent'

describe('agent memory snapshot admission', () => {
  it('reports a duplicate restored id before rereading its content', () => {
    const original = {
      id: 'same', kind: 'fact' as const, content: 'ok',
      createdAt: '2026-08-31T00:00:00.000Z', updatedAt: '2026-08-31T00:00:00.000Z',
    }
    let contentReads = 0
    let idReads = 0
    const reflected = new Proxy(original, {
      get(target, key, receiver) {
        if (key === 'id' && ++idReads === 7) return 'reported-alias'
        if (key === 'content' && ++contentReads > 2) throw new Error('late content getter')
        return Reflect.get(target, key, receiver)
      },
    })
    expect(() => AgentMemory.fromSnapshot({ version: 1, items: [original, reflected] }))
      .toThrow(new TypeError("duplicate agent memory id 'reported-alias'"))
    expect(idReads).toBe(7)
    expect(contentReads).toBe(2)
  })

  it.each([
    { content: 'oversized', maxItemChars: 2, maxStoredChars: 10,
      message: "agent memory item 'reported-alias' exceeds the 2-character limit", idReads: 7 },
    { content: 'ok', maxItemChars: 2, maxStoredChars: 3,
      message: 'agent memory snapshot exceeds the 3-character limit', idReads: 6 },
  ])('reports $message before rereading fields of the rejected item', ({
    content, maxItemChars, maxStoredChars, message, idReads,
  }) => {
    const original = {
      id: 'first', kind: 'fact' as const, content: 'ok',
      createdAt: '2026-08-31T00:00:00.000Z', updatedAt: '2026-08-31T00:00:00.000Z',
    }
    let kindReads = 0
    let reflectedIdReads = 0
    const rejected = {
      ...original,
      content,
      get id() { return ++reflectedIdReads <= 6 ? 'next' : 'reported-alias' },
      get kind(): 'fact' {
        if (++kindReads > 1) throw new Error('late kind getter')
        return 'fact'
      },
    }
    const snapshot = { version: 1 as const, items: [original, rejected] }
    expect(() => AgentMemory.fromSnapshot(snapshot, { maxItemChars, maxStoredChars }))
      .toThrow(new RangeError(message))
    expect(kindReads).toBe(1)
    expect(reflectedIdReads).toBe(idReads)
  })
})
