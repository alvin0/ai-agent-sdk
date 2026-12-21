import { expect, it } from 'vitest'
import { snapshotToolSchema } from '../../packages/core/src/agent/tool/schema-snapshot.ts'

const limits = { maxNodes: 16384, maxDepth: 32, maxArrayItems: 1024, maxObjectFields: 512,
  maxKeyBytes: 256, maxBytes: 262144 }

it('measures UTF-8 boundaries across scratch space and preserves detached data', () => {
  const key = '🌍'.repeat(64)
  const value = { [key]: ['a'.repeat(4093) + '🌍'] }
  const copy = snapshotToolSchema(value, limits)
  value[key]![0] = 'changed'
  expect(copy[key]).toEqual(['a'.repeat(4093) + '🌍'])
  expect(Object.isFrozen(copy[key])).toBe(true)
  expect(() => snapshotToolSchema({ [key + 'a']: 0 }, limits)).toThrow(/key/i)
  expect(() => snapshotToolSchema({ data: '🌍'.repeat(65536) }, limits)).toThrow(/bound/i)
})

it('stops reflection at the first offending descriptor even when later fields are hostile', () => {
  let visited = false
  const input = new Proxy({ first: Array(1025), second: 1 }, {
    getOwnPropertyDescriptor(target, key) {
      if (key === 'second') visited = true
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  expect(() => snapshotToolSchema(input, limits)).toThrow(/array/i)
  expect(visited).toBe(false)
})
