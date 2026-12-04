import { describe, expect, it, vi } from 'vitest'
import { AgentMemory } from '@alvin0/ai-agent-sdk-core/agent'

function fact(id: string, content: string) { return { id, content, kind: 'fact' as const } }

function reenterOnStore(effect: () => void): () => 'fact' {
  let reads = 0
  return () => {
    if (++reads === 2) effect()
    return 'fact'
  }
}

describe('reentrant agent memory capacity', () => {
  it('keeps a reentrant insert when the enclosing insert reaches the item limit', () => {
    const memory = new AgentMemory([], { maxItems: 1 })
    const effect = vi.fn(() => { memory.remember(fact('inner', 'longer')) })
    const kind = reenterOnStore(effect)
    expect(() => memory.remember({ id: 'outer', content: 'x', get kind() { return kind() } }))
      .toThrow(new RangeError('agent memory reached its 1-item limit'))
    expect(effect).toHaveBeenCalledTimes(1)
    expect(memory.items().map(item => item.id)).toEqual(['inner'])
    expect(memory.forget('inner')).toBe(true)
    expect(memory.remember(fact('after', 'x')).id).toBe('after')
  })

  it('retains both reentrant writes and tracks their lengths for forgetting', () => {
    const memory = new AgentMemory([], { maxItems: 2, maxItemChars: 4, maxStoredChars: 4 })
    const kind = reenterOnStore(() => { memory.remember(fact('inner', 'yyy')) })
    const outer = memory.remember({ id: 'outer', content: 'x', get kind() { return kind() } })
    expect(memory.items().map(item => item.id)).toEqual(['inner', 'outer'])
    expect(memory.items()[1]).toBe(outer)
    expect(memory.forget('inner')).toBe(true)
    expect(memory.remember(fact('after', 'zzz')).content).toBe('zzz')
  })

  it('keeps a nested write when the outer clock throws without invoking it again', () => {
    const memory = new AgentMemory([], { maxItems: 2, maxItemChars: 4, maxStoredChars: 4 })
    const original = Date.prototype.toISOString
    const failure = new Error('clock failed after a nested write')
    let first = true
    const clock = vi.spyOn(Date.prototype, 'toISOString').mockImplementation(function (this: Date) {
      if (!first) return original.call(this)
      first = false
      memory.remember(fact('inner', 'yyy'))
      throw failure
    })
    try {
      expect(() => memory.remember(fact('outer', 'x'))).toThrow(failure)
      expect(clock).toHaveBeenCalledTimes(2)
    } finally { clock.mockRestore() }
    expect(memory.items().map(item => item.id)).toEqual(['inner'])
    expect(memory.forget('inner')).toBe(true)
    expect(memory.remember(fact('after', 'xxxx')).content).toBe('xxxx')
  })

  it('rechecks cumulative capacity after a reentrant write', () => {
    const memory = new AgentMemory([], { maxItemChars: 3, maxStoredChars: 3 })
    const kind = reenterOnStore(() => { memory.remember(fact('inner', 'yyy')) })
    expect(() => memory.remember({ id: 'outer', content: 'x', get kind() { return kind() } }))
      .toThrow(new RangeError('agent memory reached its 3-character limit'))
    expect(memory.items().map(item => item.id)).toEqual(['inner'])
  })

  it('allows an enclosing write to replace a newly allocated matching id', () => {
    const memory = new AgentMemory([], { maxItems: 1, maxItemChars: 4, maxStoredChars: 4 })
    const kind = reenterOnStore(() => { memory.remember({ kind: 'fact', content: 'yyy' }) })
    const outer = memory.remember({ content: 'x', get kind() { return kind() } })
    expect(memory.items()).toEqual([outer])
    expect(outer.id).toBe('memory-1')
    expect(memory.forget(outer.id)).toBe(true)
    expect(memory.remember({ kind: 'fact', content: 'xxxx' }).id).toBe('memory-2')
  })

  it('keeps Map order when a reentrant write removes and reinserts the same id', () => {
    const memory = new AgentMemory([fact('first', 'aa'), fact('second', 'z')], {
      maxItems: 2, maxItemChars: 5, maxStoredChars: 5,
    })
    const kind = reenterOnStore(() => {
      expect(memory.forget('first')).toBe(true)
      memory.remember(fact('first', 'yyy'))
    })
    const outer = memory.remember({ id: 'first', content: 'bb', get kind() { return kind() } })
    expect(memory.items().map(item => item.id)).toEqual(['second', 'first'])
    expect(memory.items()[1]).toBe(outer)
    expect(memory.forget('first')).toBe(true)
    expect(memory.remember(fact('after', 'xxxx')).content).toBe('xxxx')
  })
})
