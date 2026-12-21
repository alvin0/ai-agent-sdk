import { AgentMemory } from '@alvin0/ai-agent-sdk-core/agent'
import { expect, it, vi } from 'vitest'

const seed = { id: 'memory-1', kind: 'fact' as const, content: 'initial' }

it.each([
  {
    key: 'id', last: 6, invalid: 'invalid id',
    error: 'agent memory id must be non-empty, at most 256 characters, and contain no whitespace',
  },
  { key: 'content', last: 3, invalid: ' ', error: 'agent memory content must be a non-empty string' },
  { key: 'kind', last: 2, invalid: 'invalid', error: "unsupported agent memory kind 'invalid'" },
])('rejects a late invalid $key without replaying getters or consuming capacity', ({ key, last, invalid, error }) => {
  let reads = 0
  const changing = {
    ...seed,
    get [key]() { return ++reads === last ? invalid : seed[key as keyof typeof seed] },
  }
  const memory = new AgentMemory([], { maxItems: 1 })
  expect(() => memory.remember(changing)).toThrow(new TypeError(error))
  expect(reads).toBe(last)
  expect(memory.items()).toEqual([])
  expect(memory.remember({ kind: 'fact', content: 'next' }).id).toBe('memory-1')
})

it('retains valid changed values and their existing getter order', () => {
  const reads: PropertyKey[] = []
  const target = { ...seed, kind: 'fact' as 'fact' | 'progress' }
  const reflected = new Proxy(target, {
    get(base, key) {
      reads.push(key)
      if (key === 'id' && reads.length === 9) return 'memory-10'
      if (key === 'content' && reads.length === 10) return ' chosen '
      if (key === 'kind' && reads.length === 11) return 'progress'
      return Reflect.get(base, key)
    },
  })
  const memory = new AgentMemory()
  expect(memory.remember(reflected)).toMatchObject({ id: 'memory-10', kind: 'progress', content: 'chosen' })
  expect(reads).toEqual(['id', 'id', 'id', 'id', 'id', 'kind', 'content', 'content', 'id', 'content', 'kind'])
  expect(AgentMemory.fromSnapshot(memory.snapshot()).remember({ kind: 'fact', content: 'next' }).id)
    .toBe('memory-11')
})

it('rejects the outer write and preserves same-id reentrant work from the late kind getter', () => {
  const memory = new AgentMemory([], { maxItems: 1, maxStoredChars: 12, maxItemChars: 12 })
  let reads = 0
  const changing = {
    ...seed,
    get kind(): 'fact' {
      if (++reads === 1) return 'fact'
      memory.remember({ ...seed, content: 'nested' })
      return 'invalid' as unknown as 'fact'
    },
  }
  expect(() => memory.remember(changing)).toThrow(new TypeError("unsupported agent memory kind 'invalid'"))
  expect(reads).toBe(2)
  expect(memory.items()).toMatchObject([{ ...seed, content: 'nested' }])
  expect(memory.forget(seed.id)).toBe(true)
  expect(memory.remember({ kind: 'fact', content: 'next' }).id).toBe('memory-2')
})

it('keeps reentrant capacity rejection ahead of a late invalid kind', () => {
  const memory = new AgentMemory([], { maxItems: 1, maxStoredChars: 12, maxItemChars: 12 })
  let reads = 0
  const changing = {
    ...seed,
    get kind(): 'fact' {
      if (++reads === 1) return 'fact'
      memory.remember({ ...seed, id: 'nested' })
      return 'invalid' as unknown as 'fact'
    },
  }
  expect(() => memory.remember(changing)).toThrow(new RangeError('agent memory reached its 1-item limit'))
  expect(reads).toBe(2)
  expect(memory.items()).toMatchObject([{ ...seed, id: 'nested' }])
})

it('replans capacity if freezing a record with a late selected id reenters a write', () => {
  const memory = new AgentMemory([], { maxItems: 1 })
  const lateId = 'late'
  const freeze = Object.freeze
  let reads = 0
  let reentered = false
  const spy = vi.spyOn(Object, 'freeze').mockImplementation(value => {
    if (value !== null && typeof value === 'object' && 'id' in value && value.id === lateId) {
      reentered = true
      memory.remember({ ...seed, id: 'nested' })
    }
    return freeze(value)
  })
  let error: unknown
  try {
    memory.remember({ ...seed, get id() { return ++reads === 6 ? lateId : seed.id } })
  } catch (caught) {
    error = caught
  } finally { spy.mockRestore() }
  expect(error).toEqual(new RangeError('agent memory reached its 1-item limit'))
  expect(reentered).toBe(true)
  expect(memory.items()).toMatchObject([{ ...seed, id: 'nested' }])
})
