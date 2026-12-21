import { describe, expect, it } from 'vitest'
import { deepFreeze } from '../../packages/core/src/primitives/freeze.ts'
import recording from '../fixtures/parity/primitives/deep-freeze.json'

describe('deep freeze parity', () => {
  it.each(recording)('walks $input in the recorded order', ({ input, visited }) => {
    const actual: string[] = []
    function observe(value: unknown, path = ''): unknown {
      if (value === null || typeof value !== 'object') return value
      const record = value as Record<string, unknown>
      for (const key of Object.keys(record)) record[key] = observe(record[key], path + '/' + key)
      return new Proxy(record, {
        preventExtensions(target) {
          actual.push(path)
          return Reflect.preventExtensions(target)
        },
      })
    }

    const value = observe(structuredClone(input))
    expect(deepFreeze(value)).toBe(value)
    expect(actual).toEqual(visited)
  })

  it('keeps cycles and propagates the original getter error', () => {
    const root: { self?: unknown } = {}
    root.self = root
    expect(deepFreeze(root)).toBe(root)
    expect(Object.isFrozen(root)).toBe(true)

    const failure = new Error('freeze getter')
    let thrown: unknown
    try {
      deepFreeze({ get value(): never { throw failure } })
    } catch (error) {
      thrown = error
    }
    expect(thrown).toBe(failure)
  })
})
