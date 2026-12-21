import { expect, it } from 'vitest'
import { validateBatchResult } from '../../../packages/core/src/embedding/validation.ts'

it('rejects sparse vectors from JavaScript adapters instead of accepting holes as numbers', () => {
  expect(() => validateBatchResult({
    provider: 'custom', model: 'embedding', purpose: 'retrieval-document', truncation: 'reject',
    dimensions: 2, items: [{ index: 0, contentParts: [{ type: 'text', text: 'hello' }] }],
  }, { vectors: [{ index: 0, values: new Array(2) }] })).toThrowError(
    expect.objectContaining({ code: 'EMBEDDING_VECTOR_VALUE_INVALID' }),
  )
})

const sameBatch = {
  provider: 'custom', model: 'embedding', purpose: 'retrieval-document', truncation: 'reject',
  dimensions: 2, items: [{ index: 0, contentParts: [{ type: 'text', text: 'hello' }] }],
} as const

it('keeps inherited numeric values and signed zero on the original vector array', () => {
  const inherited = Object.create(Array.prototype) as object
  Object.defineProperty(inherited, '0', { value: -0 })
  const values: number[] = new Array(2)
  values[1] = 2
  Object.setPrototypeOf(values, inherited)
  const result = { vectors: [{ index: -0, values }] }
  expect(() => validateBatchResult(sameBatch, result)).not.toThrow()
  expect(result.vectors[0]?.values).toBe(values)
  expect(Object.is(result.vectors[0]?.values[0], -0)).toBe(true)
})

it('rejects typed-array values and gives the first invalid value priority over later getters', () => {
  const typed = new Float64Array([1, 2]) as unknown as readonly number[]
  expect(() => validateBatchResult(sameBatch, { vectors: [{ index: 0, values: typed }] })).toThrowError(
    expect.objectContaining({ code: 'EMBEDDING_RESPONSE_MALFORMED', itemIndexes: [0] }),
  )
  const untouched = new Error('the remaining vector is unread')
  const first = new Proxy([NaN, 2], {
    get(source, key, receiver) {
      if (key === '1') throw untouched
      return Reflect.get(source, key, receiver)
    },
  })
  const batch = { ...sameBatch, items: [...sameBatch.items, { ...sameBatch.items[0], index: 1 }] }
  expect(() => validateBatchResult(batch, { vectors: [{ index: 0, values: first }, {
    index: 1, get values(): never { throw untouched },
  }] })).toThrowError(expect.objectContaining({ code: 'EMBEDDING_VECTOR_VALUE_INVALID', itemIndexes: [0] }))
})

it('closes an adapter-defined value iterator at the first non-finite value', () => {
  const values = [1, 2]
  const reads: string[] = []
  Object.defineProperty(values, Symbol.iterator, {
    value: function* () {
      try {
        reads.push('first')
        yield Number.POSITIVE_INFINITY
        reads.push('unread')
        yield 2
      } finally {
        reads.push('closed')
      }
    },
  })
  expect(() => validateBatchResult(sameBatch, { vectors: [{ index: 0, values }] })).toThrowError(
    expect.objectContaining({ code: 'EMBEDDING_VECTOR_VALUE_INVALID', itemIndexes: [0] }),
  )
  expect(reads).toEqual(['first', 'closed'])
})
