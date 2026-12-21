import { describe, expect, it } from 'vitest'
import { callConfigEquals, type CallConfig } from '../../packages/core/src/contract/call-config.ts'
import recording from '../fixtures/parity/contract/call-config.json'

describe('call config equality parity', () => {
  it.each(recording)('compares $left with $right', ({ left, right, equal }) => {
    expect(callConfigEquals(left as CallConfig, right as CallConfig)).toBe(equal)
  })

  it('short-circuits before reading later fields', () => {
    const failure = new Error('temperature getter')
    const right = { provider: 'route', model: 'model', get temperature(): never { throw failure } }

    expect(callConfigEquals({ provider: 'other', model: 'model' }, right)).toBe(false)
    expect(() => callConfigEquals({ provider: 'route', model: 'model' }, right)).toThrow(failure)
  })
})
