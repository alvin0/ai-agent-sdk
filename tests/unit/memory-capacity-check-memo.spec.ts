import { AgentMemory } from '@alvin0/ai-agent-sdk-core/memory'
import { expect, it } from 'vitest'

const options = { maxItems: 2, maxItemChars: 8, maxStoredChars: 8 }
const fact = (id: string, content: string) => ({ id, kind: 'fact' as const, content })

it('keeps same-width upserts interchangeable and applies later width changes', () => {
  const memory = new AgentMemory([fact('a', 'a1'), fact('b', 'b2')], options)
  memory.remember(fact('a', 'aa'))
  memory.remember(fact('b', 'bb'))
  memory.remember(fact('a', 'ab'))
  expect(memory.remember(fact('b', 'bbbbbb')).content).toBe('bbbbbb')
  expect(memory.remember(fact('a', 'ba')).content).toBe('ba')
  expect(() => memory.remember(fact('a', 'too'))).toThrow(new RangeError('agent memory reached its 8-character limit'))
  expect(memory.items().map(({ content }) => content)).toEqual(['ba', 'bbbbbb'])
})

it('keeps forget, generated insertion, and restores consistent after same-width updates', () => {
  const memory = new AgentMemory([fact('a', 'aaaa'), fact('b', 'bbbb')], options)
  memory.remember(fact('a', 'cccc'))
  expect(memory.forget('a')).toBe(true)
  expect(memory.remember({ kind: 'fact', content: 'aa' }).id).toBe('memory-1')
  const restored = AgentMemory.fromSnapshot(memory.snapshot(), options)
  restored.remember(fact('b', 'cccc'))
  restored.remember(fact('memory-1', 'bb'))
  expect(restored.remember(fact('b', 'bbbbb')).content).toBe('bbbbb')
  expect(() => restored.remember(fact('memory-1', 'cccc'))).toThrow(new RangeError(
    'agent memory reached its 8-character limit',
  ))
  expect(restored.items().map(({ id }) => id)).toEqual(['b', 'memory-1'])
})

it('replans from the nested write after an outer same-width capacity check', () => {
  const memory = new AgentMemory([fact('a', 'aa'), fact('b', 'bb')], options)
  memory.remember(fact('a', 'ba'))
  let reads = 0
  memory.remember({
    ...fact('a', 'ab'),
    get kind(): 'fact' {
      if (++reads === 2) memory.remember(fact('b', 'bbbbbb'))
      return 'fact'
    },
  })
  expect(reads).toBe(2)
  expect(() => memory.remember(fact('a', 'aaa'))).toThrow(new RangeError('agent memory reached its 8-character limit'))
  expect(memory.items().map(({ content }) => content)).toEqual(['ab', 'bbbbbb'])
})
