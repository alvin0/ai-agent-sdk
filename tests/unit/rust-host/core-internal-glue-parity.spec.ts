import { describe, expect, it } from 'vitest'
import recordings from '../../fixtures/parity/core-internal/typescript.json'
import { replay } from '../../fixtures/parity/core-internal/replay.ts'
import { isJsonValue } from '../../../packages/core/src/primitives/json.ts'
import { snapshotJsonValue } from '../../../packages/core/src/primitives/json-snapshot.ts'
import { captureContextSection } from '../../../packages/core/src/internal/rust-host/agent-context.ts'

describe('Core internal glue parity', () => {
  for (const { operation, input, expected } of recordings) {
    it(operation, () => {
      expect(JSON.parse(JSON.stringify(replay(operation, input)))).toEqual(expected)
    })
  }

  it('retains a bound section receiver and its thrown value', () => {
    const thrown = Symbol('section error')
    const section = {
      id: 'example',
      resolve() {
        expect(this).toBe(section)
        throw thrown
      },
    }
    const captured = captureContextSection(section)
    expect(Object.isFrozen(captured)).toBe(true)
    try {
      captured.resolve({} as never)
      expect.fail('expected the resolver to throw')
    } catch (error) {
      expect(error).toBe(thrown)
    }
  })

  it('retains UTF-16 property keys and avoids evaluating accessor properties', () => {
    const limits = { maxDepth: 4, maxNodes: 30, maxBytes: 500, maxObjectFields: 12, maxArrayItems: 12, maxKeyBytes: 50 }
    const unusual = String.fromCharCode(0xd800) + '\uE000'
    expect(snapshotJsonValue({ [unusual]: unusual }, limits)).toEqual({ [unusual]: unusual })
    const read = () => { throw new Error('getter was evaluated') }
    expect(isJsonValue(Object.defineProperty({}, 'value', { enumerable: true, get: read }))).toBe(false)
  })

  it('uses the UTF-8 byte boundary for property keys on both sides of the limit', () => {
    const limits = { maxDepth: 4, maxNodes: 30, maxBytes: 500, maxObjectFields: 12, maxArrayItems: 12 }
    const encoder = new TextEncoder()
    const characters = ['x', '\0', 'é', '🧪', '\ud800', '\udfff', '\uE000']
    for (const first of characters) {
      for (const second of characters) {
        const key = first + second
        const maxKeyBytes = encoder.encode(key).length
        const input = { [key]: [first, second] }
        expect(snapshotJsonValue(input, { ...limits, maxKeyBytes })).toEqual(input)
        expect(() => snapshotJsonValue(input, { ...limits, maxKeyBytes: maxKeyBytes - 1 }))
          .toThrow('JSON object key exceeds its bound')
      }
    }
  })

  it('validates deep JSON iteratively and only rejects references on the active path', () => {
    const leaf = { value: 'shared' }
    let nested: unknown = leaf
    for (let depth = 0; depth < 20_000; depth++) nested = [nested]
    expect(isJsonValue({ nested, leaf })).toBe(true)
    const cyclic: unknown[] = [leaf]
    cyclic.push({ descendant: cyclic })
    expect(isJsonValue(cyclic)).toBe(false)
    expect(isJsonValue([leaf, { nested: [leaf] }])).toBe(true)
    expect(isJsonValue([leaf, , leaf])).toBe(false)
  })
})
