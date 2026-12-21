import { describe, expect, it } from 'vitest'
import { isNativeToolSchema, type ModelToolSchema } from '../../packages/core/src/contract/tool.ts'
import recording from '../fixtures/parity/contract/native-tool.json'

describe('native tool schema predicate parity', () => {
  it.each(recording)('classifies $input', ({ input, native }) => {
    expect(isNativeToolSchema(input as ModelToolSchema)).toBe(native)
  })

  it('reads an inherited type only when the property exists', () => {
    let reads = 0
    const input = Object.create({ get type() { reads++; return 'native' } }) as ModelToolSchema
    expect(isNativeToolSchema(input)).toBe(true)
    expect(reads).toBe(1)
  })
})
