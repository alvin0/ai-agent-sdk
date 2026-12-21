import { normalizeResolvedModelInfo, resolveCallWithModelInfo } from '../../../packages/core/src/runtime/model-metadata.ts'
import type { ResolvedModelInfo } from '../../../packages/core/src/contract/model-info.ts'
import { expect, it } from 'vitest'
import { resolvedCatalogModelInfo } from '../../../packages/provider-http/src/base/transport.ts'

it('preserves catalog getter order on a dropped route window and stops at the first match', () => {
  const reads: string[] = []
  const item = new Proxy({ id: 'x', maxTokens: 200, outputModalities: ['text'] as const }, {
    get(target, key, receiver) {
      reads.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  const result = resolvedCatalogModelInfo('p', 'x', [item, { get id(): string { throw Error() } }], 20, 100)
  expect(result).toEqual({ provider: 'p', id: 'x', name: 'x', maxOutputTokens: 200,
    outputModalities: ['text'], defaultMaxTokens: 20 })
  expect(reads).toEqual(['id', 'maxContextWindow', 'contextWindow', 'defaultContextWindow', 'maxTokens',
    'defaultMaxTokens', 'id', 'name', 'id', 'description', 'inputModalities', 'outputModalities',
    'outputModalities', 'nativeTools', 'maxTokens', 'maxTokens', 'reasoning', 'outputModalities',
    'outputModalities', 'defaultContextWindow', 'maxContextWindow', 'standardPriceInputTokens',
    'contextWindow', 'defaultMaxTokens', 'maxTokens', 'maxTokens'])
})

it('fails before reading the output default when the context is invalid', () => {
  const item = { id: 'x', contextWindow: 12, maxContextWindow: 10, get defaultMaxTokens(): number { throw Error() } }
  expect(() => resolvedCatalogModelInfo('p', 'x', [item])).toThrow(RangeError)
})

it('reads a changing output ceiling again after dropping a window', () => {
  const ceilings = [200, 200, 200, 120, 150]
  const info = resolvedCatalogModelInfo('p', 'x', [{ id: 'x', get maxTokens() { return ceilings.shift()! } }], 20, 100)
  expect(info.maxOutputTokens).toBe(200)
  expect(info.defaultMaxTokens).toBe(120)
  expect(ceilings).toEqual([])
})

it('revalidates edited metadata and retains the baseline call property reads', () => {
  const info = resolvedCatalogModelInfo('p', 'x', [{ id: 'x', contextWindow: 100, maxTokens: 20 }])
  const normalize = () => normalizeResolvedModelInfo('p', 'x', info as unknown as ResolvedModelInfo, { maxBytes: 2048 })
  const admitted = normalize()
  info.context!.contextWindow = 15
  expect(normalize).toThrow(/headroom/)
  const reads: PropertyKey[] = []
  const config = new Proxy({ provider: 'p', model: 'x' }, {
    get(target, key, receiver) {
      reads.push(key)
      return Reflect.get(target, key, receiver)
    },
  })
  expect(resolveCallWithModelInfo(config, admitted).config.maxTokens).toBe(20)
  expect(reads).toEqual(['reasoningEffort', 'contextWindow', 'inputModalities', 'maxTokens',
    'provider', 'model', 'temperature', 'topP', 'stop', 'contextWindow', 'inputModalities'])
})

it('preserves catalog and call layouts, aliases, and the public freeze boundary', () => {
  const normalize = (info: ReturnType<typeof resolvedCatalogModelInfo>) =>
    normalizeResolvedModelInfo('p', 'x', info as unknown as ResolvedModelInfo, { maxBytes: 2048 })
  const raw = resolvedCatalogModelInfo('p', 'x', [], 30, 90)
  expect(raw).toEqual({ provider: 'p', id: 'x', name: 'x', defaultMaxTokens: 30,
    context: { contextWindow: 90, defaultContextWindow: 90 } })
  expect(Object.isFrozen(raw)).toBe(false)
  const first = normalize(raw)
  raw.context!.contextWindow = 91
  const second = normalize(raw)
  expect(first.context?.contextWindow).toBe(90)
  expect(second.context?.contextWindow).toBe(91)
  expect([first, first.context, first.inputModalities].every(Object.isFrozen)).toBe(true)
  const stop = ['halt']
  const inputModalities = ['text'] as const
  const config = { provider: 'p', model: 'x', stop, inputModalities, temperature: 0, topP: 0.25 }
  const result = resolveCallWithModelInfo(config, second)
  expect(result.config).toEqual({ ...config, maxTokens: 30 })
  expect(result.context).toBe(second.context)
  expect(result.inputModalities).toBe(inputModalities)
  expect(result.config.inputModalities).not.toBe(inputModalities)
  expect(result.config.stop).not.toBe(stop)
  expect(Object.isFrozen(result.config)).toBe(false)
  const noDefault = normalize(resolvedCatalogModelInfo('p', 'x', [], undefined, 60))
  expect(resolveCallWithModelInfo(config, noDefault, { maxTokens: 60 }).config).not.toHaveProperty('maxTokens')
  expect(resolveCallWithModelInfo(config, noDefault, { maxTokens: 50 }).config.maxTokens).toBe(50)
})

it('never reuses stale capacity after descriptor replacement or a changed output getter', () => {
  const info = resolvedCatalogModelInfo('p', 'x', [{ id: 'x', contextWindow: 200, maxTokens: 40 }])
  Object.defineProperty(info.context, 'contextWindow', { get: () => 20 })
  expect(() => normalizeResolvedModelInfo('p', 'x', info as unknown as ResolvedModelInfo,
    { maxBytes: 2048 })).toThrow(/headroom/)
  const values = [undefined, ['text'], ['image']]
  const selected = resolvedCatalogModelInfo('p', 'x', [{
    id: 'x', get outputModalities() { return values.shift() as ['image'] },
  }])
  expect(selected.outputModalities).toEqual(['image'])
  expect(values).toHaveLength(0)
})
