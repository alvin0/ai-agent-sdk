import { expect, it } from 'vitest'
import { captureHandleOptions } from '../../../packages/core/src/composition/embedding/manager-options.ts'
import { EmbeddingRegistry } from '../../../packages/core/src/composition/embedding/registry.ts'
import { EmbeddingAdapter } from '../../../packages/core/src/embedding/adapter.ts'
import { unknownEmbeddingModel } from '../../../packages/core/src/embedding/catalog.ts'
import type { EmbeddingError } from '../../../packages/core/src/embedding/errors.ts'
import type { EmbeddingBatchRequest } from '../../../packages/core/src/embedding/request.ts'
import type { ModelInvocationContext } from '../../../packages/core/src/observation/report.ts'

function logged<T extends object>(reads: string[], name: string, source: T): T {
  return new Proxy(source, {
    get(target, key, receiver) {
      if (typeof key === 'string') reads.push(name + key)
      return Reflect.get(target, key, receiver)
    },
  })
}

it('captures options in observable order, copying limits, cache, and fallback entries', () => {
  const reads: string[] = []
  const store = { get() {}, set() {} }
  const snapshot = captureHandleOptions(logged(reads, '', {
    provider: 'mock', model: 'm', dimensions: 3, concurrency: 2,
    batchLimits: logged(reads, 'limits.', { maxItems: 4 }),
    cache: logged(reads, 'cache.', { scope: 'cache', store }),
    compatibilityIdentity: 'same',
    fallback: [logged(reads, 'fallback.', { model: 'second', compatibilityIdentity: 'same' })],
  }))
  expect(reads).toEqual([
    'fallback', 'provider', 'model', 'dimensions', 'dimensions', 'truncation', 'expectedSpace',
    'concurrency', 'concurrency', 'batchLimits', 'batchLimits', 'limits.maxItems', 'cache', 'cache',
    'cache.scope', 'cache.store', 'compatibilityIdentity', 'compatibilityIdentity',
    'fallback.model', 'fallback.compatibilityIdentity',
  ])
  expect(snapshot.cache?.store).toBe(store)
  expect([snapshot, snapshot.batchLimits, snapshot.cache, snapshot.fallback, snapshot.fallback?.[0]]
    .every(Object.isFrozen)).toBe(true)
})

it('stops at the first bad option before reading later accessors', () => {
  const reads: string[] = []
  const source = logged(reads, '', {
    provider: 'mock', model: 'm', cache: 19,
    get compatibilityIdentity() { throw new Error('later') },
  })
  let fault: EmbeddingError | undefined
  try { captureHandleOptions(source) } catch (error) { fault = error as EmbeddingError }
  expect(reads).toEqual(['fallback', 'provider', 'model', 'dimensions', 'truncation', 'expectedSpace',
    'concurrency', 'batchLimits', 'cache', 'cache'])
  expect([fault?.code, fault?.message]).toMatchInlineSnapshot(`
    [
      "EMBEDDING_CONFIGURATION_INVALID",
      "\`cache\` must be an object when it is provided",
    ]
  `)
})

class Adapter extends EmbeddingAdapter {
  readonly contexts: (ModelInvocationContext | undefined)[] = []
  async embedBatch(_request: EmbeddingBatchRequest, context?: ModelInvocationContext) {
    this.contexts.push(context)
    return { vectors: [] }
  }
}

it('preserves the default preparation read order, suppressed capability getters, and receiver', async () => {
  const reads: string[] = []
  const model = logged(reads, '', {
    ...unknownEmbeddingModel('p|a', 'm\\x'),
    compatibilityIdentity: { state: 'supported' as const, value: 'id|\\' },
    modelRevision: 'revision',
    maxBatchItems: { get state(): 'unknown' { throw new Error('a valid override suppresses this') } },
  })
  const adapter = new Adapter()
  const signal = new AbortController().signal
  adapter.resolveEmbeddingModel = async (_provider, _id, actual) => {
    expect(actual).toBe(signal)
    return model
  }
  const limits = logged(reads, 'limits.', { maxItems: 2 })
  const options = logged(reads, 'options.', { dimensions: 3, limits })
  const context = {} as ModelInvocationContext
  const prepared = await adapter.prepareEmbeddingCall('p', 'm', options, signal, context)
  expect(reads).toMatchInlineSnapshot(`
    [
      "then",
      "provider",
      "id",
      "compatibilityIdentity",
      "compatibilityIdentity",
      "representation",
      "defaultDimensions",
      "modelRevision",
      "modelRevision",
      "options.dimensions",
      "options.documentRecipeRevision",
      "options.queryRecipeRevision",
      "options.profileRevision",
      "options.limits",
      "limits.maxItems",
      "maxBatchItems",
      "limits.maxTokens",
      "maxBatchTokens",
      "limits.maxBytes",
      "maxBatchBytes",
      "limits.estimateTokens",
    ]
  `)
  expect(prepared.model).toBe(model)
  expect(Object.isFrozen(prepared)).toBe(true)
  expect(prepared.spaceId).toMatchInlineSnapshot(`"emb:1|id\\|\\\\|3|dense-float32|unknown|none|1"`)
  const dispatch = prepared.embedBatch
  const other = {} as ModelInvocationContext
  await dispatch({} as EmbeddingBatchRequest)
  await dispatch({} as EmbeddingBatchRequest, other)
  expect(adapter.contexts[0]).toBe(context)
  expect(adapter.contexts[1]).toBe(other)
})

it('publishes the complete route set and preserves exact-match precedence through disposal', () => {
  const registry = new EmbeddingRegistry()
  const seen: string[][] = []
  const off = registry.onAdaptersUpdated(() => { seen.push([...registry.listRoutes()]) })
  const common = new Adapter()
  const exact = new Adapter()
  const wide = registry.registerEmbeddingAdapter(['a', 'b'], common)
  const scoped = registry.registerEmbeddingAdapter(['a'], exact, ['m'])
  expect(registry.resolve('a', 'm').adapter).toBe(exact)
  expect(registry.resolve('a', 'other').adapter).toBe(common)
  scoped()
  expect(registry.resolve('a', 'm').adapter).toBe(common)
  off()
  wide()
  expect(seen).toEqual([['a', 'b'], ['a', 'b'], ['a', 'b']])
  expect(registry.listRoutes()).toEqual([])
})
