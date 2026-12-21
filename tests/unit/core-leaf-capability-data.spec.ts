import { describe, expect, it } from 'vitest'
import { arrayData, boundedText, capturedMethod, ownData } from '../../packages/core/src/capability/common/data.ts'
import recording from '../fixtures/parity/capability/data.json'

describe('capability data parity', () => {
  it.each(recording)('replays $name with a bound of $limit', ({ name, value, limit, result, error }) => {
    const read = () => name === 'boundedText' ? boundedText(value, limit) : arrayData(value, limit)
    if (error !== undefined) expect(read).toThrow(error.message)
    else expect(read()).toEqual(result)
  })

  it('captures the original method and receiver without reading data accessors', () => {
    const failure = new Error('getter')
    const owner = { title: 'captured', get data(): never { throw failure },
      method(value: string) { return [this.title, value] } }
    const invoke = capturedMethod<[string], string[]>(owner, 'method')
    owner.method = () => ['replacement']
    expect(invoke('argument')).toEqual(['captured', 'argument'])
    expect(() => ownData(owner, 'data')).toThrow('Composition metadata must not use accessors')
  })
})
