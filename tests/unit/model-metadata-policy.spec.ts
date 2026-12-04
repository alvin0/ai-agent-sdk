import { describe, expect, it } from 'vitest'
import type { ResolvedModelInfo } from '../../packages/core/src/contract/model-info.ts'
import { normalizeResolvedModelInfo } from '../../packages/core/src/runtime/model-metadata.ts'

function metadata(): ResolvedModelInfo {
  return { provider: 'route', id: 'model', name: 'Model', context: { contextWindow: 100 } }
}

const options = { maxBytes: 100_000 }

describe('resolved model metadata validation', () => {
  it('stops after the earlier numeric policy failure once all policy fields have been read', () => {
    const reads: string[] = []
    const context = {
      contextWindow: 100,
      get maxContextWindow() { reads.push('maximum'); return 0 },
      get defaultContextWindow() { reads.push('default'); return 100 },
      get standardPriceInputTokens() { reads.push('pricing'); return 80 },
    }
    const value = { ...metadata(), context, get maxOutputTokens() { reads.push('output'); return 75 } }
    expect(() => normalizeResolvedModelInfo('route', 'model', value, options)).toThrow('invalid context policy')
    expect(reads).toEqual(['maximum', 'default', 'pricing'])
  })

  it('retains property rereads and JavaScript coercion in an accessor-backed model', () => {
    const failure = new Error('accessor coercion')
    const reads: string[] = []
    const context = {
      get contextWindow() {
        reads.push('window')
        return reads.length === 1 ? 100 : { valueOf() { reads.push('coerce'); throw failure } }
      },
    }
    const value = { ...metadata(), context } as unknown as ResolvedModelInfo
    let actual: unknown
    try { normalizeResolvedModelInfo('route', 'model', value, options) }
    catch (error) { actual = error }
    expect(actual).toBe(failure)
    expect(reads).toEqual(['window', 'window', 'coerce'])
  })

  it('preserves exact surrogate IDs, capabilities and type errors from custom collection access', () => {
    const value = {
      ...metadata(),
      inputModalities: ['\ud800', '\ufffd'],
      reasoning: { efforts: [{ id: '\ud800', name: 'One' }, { id: '\ufffd', name: 'Two' }] },
    } as unknown as ResolvedModelInfo
    const result = normalizeResolvedModelInfo('route', 'model', value, options)
    expect(result.inputModalities).toEqual(['\ud800', '\ufffd'])
    expect(result.reasoning?.efforts.map(effort => effort.id)).toEqual(['\ud800', '\ufffd'])
    const duplicate = { ...value, inputModalities: ['\ud800', '\ud800'] } as unknown as ResolvedModelInfo
    expect(() => normalizeResolvedModelInfo('route', 'model', duplicate, options)).toThrow('invalid input modalities')

    const failure = new TypeError('custom iterator')
    Object.defineProperty(value.inputModalities!, Symbol.iterator, { get() { throw failure } })
    let actual: unknown
    try { normalizeResolvedModelInfo('route', 'model', value, options) }
    catch (error) { actual = error }
    expect(actual).toBe(failure)
  })
})
