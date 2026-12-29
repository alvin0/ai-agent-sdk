import { afterEach, expect, it, vi } from 'vitest'
import { createEmbeddingModelHandle } from '../../../packages/core/src/composition/embedding/handle.ts'
import type { EmbeddingOperationScheduler } from '../../../packages/core/src/composition/embedding/handle-types.ts'
import * as observation from '../../../packages/core/src/composition/embedding/observation.ts'
import type { EmbeddingCacheEntry } from '../../../packages/core/src/embedding/handle.ts'
import type { PreparedEmbeddingCall } from '../../../packages/core/src/embedding/adapter.ts'
import { EmbeddingError } from '../../../packages/core/src/embedding/errors.ts'
import { FakeEmbeddingAdapter, fakeEmbeddingModel, supported } from '../../fixtures/embedding/fake-adapter.ts'

const operations: EmbeddingOperationScheduler = {
  execute: async (_, options, work) => work({
    signal: options.signal ?? new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}
const purpose = 'retrieval-query'
const common = { provider: 'fake', model: 'm', dimensions: 2 }
afterEach(() => { vi.restoreAllMocks() })

it('keys isolated UTF-16 surrogates like the replacement character and freezes only the cache copy', async () => {
  const cache = new Map<string, EmbeddingCacheEntry>()
  const keys: string[] = []
  const values = [-0, Math.PI]
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  vi.spyOn(adapter, 'embedBatch').mockResolvedValue({ vectors: [{ index: 0, values }] })
  const handle = createEmbeddingModelHandle({
    operations, adapter,
    options: { ...common, cache: { scope: 'tenant', store: {
      get(key) { keys.push(key); return cache.get(key) },
      set(key, entry) { cache.set(key, entry) },
    } } },
  })
  const first = await handle.embed({ value: '\ud800', purpose })
  const second = await handle.embed({ value: '\ufffd', purpose })
  expect(keys).toHaveLength(2)
  expect(keys[0]).toBe(keys[1])
  expect(first.embedding).toBe(values)
  expect(Object.isFrozen(first.embedding)).toBe(false)
  expect(second.embedding).not.toBe(first.embedding)
  expect(second.embedding).toEqual(values)
  expect(Object.isFrozen(second.embedding)).toBe(true)
  expect(second.usage.inputsFromCache).toBe(1)
  expect([first, first.usage, first.warnings, second].every(Object.isFrozen)).toBe(true)
})

function observe(trace: string[]) {
  vi.spyOn(observation, 'beginEmbeddingCallObservation').mockImplementation(() => ({
    context: undefined,
    beginBatch({ batchIndex }) {
      trace.push('begin ' + batchIndex)
      return { context: undefined, end(status) { trace.push('end ' + batchIndex + ' ' + status) } }
    },
    end({ status, providerAttempts }) { trace.push('end ' + status + ' ' + providerAttempts) },
  }))
}

it.each([1, 2])('orders reads, estimator lookahead, dispatch, writes and observation at concurrency %i',
  async concurrency => {
    const trace: string[] = []
    observe(trace)
    const model = fakeEmbeddingModel('fake', 'm', { maxInputTokens: supported(9) })
    const adapter = new FakeEmbeddingAdapter({ dimensions: 2, model })
    const prepare = adapter.prepareEmbeddingCall.bind(adapter)
    vi.spyOn(adapter, 'prepareEmbeddingCall').mockImplementation(async (...args) => {
      trace.push('prepare')
      const snapshot = await prepare(...args)
      return { ...snapshot, async embedBatch(batch) {
        const index = batch.items[0]!.index
        trace.push('send ' + index)
        return { vectors: [{ index, values: [index, 1] }] }
      } }
    })
    const handle = createEmbeddingModelHandle({
      operations, adapter, options: { ...common, concurrency,
        batchLimits: { maxItems: 1, estimateTokens(text) { trace.push('estimate ' + text); return 1 } },
        cache: { scope: 'test', store: {
          get() { trace.push('get'); return undefined },
          set(_, entry) { trace.push('set ' + entry.values[0]) },
        } },
      },
    })
    await handle.embedMany({ purpose, values: ['a', 'b', 'c'] }).then(() => trace.push('resolved'))
    if (concurrency === 1) expect(trace).toMatchInlineSnapshot(`
      [
        "prepare",
        "estimate a",
        "estimate b",
        "estimate c",
        "get",
        "get",
        "get",
        "estimate a",
        "estimate b",
        "begin 0",
        "send 0",
        "set 0",
        "end 0 success",
        "estimate c",
        "begin 1",
        "send 1",
        "set 1",
        "end 1 success",
        "begin 2",
        "send 2",
        "set 2",
        "end 2 success",
        "end success 3",
        "resolved",
      ]
    `)
    else expect(trace).toMatchInlineSnapshot(`
      [
        "prepare",
        "estimate a",
        "estimate b",
        "estimate c",
        "get",
        "get",
        "get",
        "estimate a",
        "estimate b",
        "begin 0",
        "send 0",
        "estimate c",
        "set 0",
        "begin 1",
        "send 1",
        "end 0 success",
        "set 1",
        "end 1 success",
        "begin 2",
        "send 2",
        "set 2",
        "end 2 success",
        "end success 3",
        "resolved",
      ]
    `)
  })

it.each(['before', 'inside', 'settled', 'late'])('compares cancellation %s with a settled batch', async timing => {
  const trace: string[] = []
  observe(trace)
  const controller = new AbortController()
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  const prepare = adapter.prepareEmbeddingCall.bind(adapter)
  vi.spyOn(adapter, 'prepareEmbeddingCall').mockImplementation(async (...args): Promise<PreparedEmbeddingCall> => {
    trace.push('prepare')
    const prepared = await prepare(...args)
    return { ...prepared, async embedBatch() {
      trace.push('send')
      if (timing === 'inside') controller.abort()
      if (timing === 'settled') queueMicrotask(() => controller.abort())
      return { vectors: [{ index: 0, values: [1, 2] }] }
    } }
  })
  const handle = createEmbeddingModelHandle({ operations, adapter, options: { ...common, concurrency: 1 } })
  if (timing === 'before') controller.abort()
  try {
    await handle.embed({ purpose, value: 'a', signal: controller.signal })
    trace.push('resolved')
    if (timing === 'late') controller.abort()
  } catch (error) {
    trace.push((error as EmbeddingError).code)
  }
  if (timing === 'before') expect(trace).toMatchInlineSnapshot(`
    [
      "prepare",
      "end aborted 0",
      "EMBEDDING_ABORTED",
    ]
  `)
  else if (timing === 'late') expect(trace).toMatchInlineSnapshot(`
    [
      "prepare",
      "begin 0",
      "send",
      "end 0 success",
      "end success 1",
      "resolved",
    ]
  `)
  else expect(trace).toMatchInlineSnapshot(`
    [
      "prepare",
      "begin 0",
      "send",
      "end 0 success",
      "end aborted 1",
      "EMBEDDING_ABORTED",
    ]
  `)
})

it('preserves a provider EmbeddingError by identity and reads input accessors in order', async () => {
  const cause = new EmbeddingError('same instance', 'PROVIDER_FAILURE')
  const trace: string[] = []
  const adapter = new FakeEmbeddingAdapter({ errorFor: () => cause, dimensions: 2 })
  const handle = createEmbeddingModelHandle({ operations, adapter, options: common })
  const input = {
    get purpose(): typeof purpose { trace.push('purpose'); return purpose },
    get values() { trace.push('values'); return ['a'] },
    get signal() { trace.push('signal'); return new AbortController().signal },
  }
  Object.defineProperty(input, 'expectedSpace', {
    enumerable: true, get() { trace.push('space'); return undefined },
  })
  await expect(handle.embedMany(input)).rejects.toBe(cause)
  expect(trace).toEqual(['purpose', 'values', 'signal', 'space'])
})

function deferred() {
  let resolve!: () => void
  const promise = new Promise<void>(done => { resolve = done })
  return { promise, resolve }
}

it('drains admitted siblings after abort without sending the remaining texts', async () => {
  const trace: string[] = []
  observe(trace)
  const controller = new AbortController()
  const both = deferred()
  const holds = [deferred(), deferred()]
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  vi.spyOn(adapter, 'embedBatch').mockImplementation(async request => {
    const index = request.items[0]!.index
    trace.push('send ' + index)
    if (index === 1) both.resolve()
    await holds[index]!.promise
    trace.push('reply ' + index)
    return { vectors: [{ index, values: [index, 1] }] }
  })
  const handle = createEmbeddingModelHandle({
    operations, adapter, options: { ...common, concurrency: 2, batchLimits: { maxItems: 1 } },
  })
  const running = handle.embedMany({ purpose, values: ['a', 'b', 'c'], signal: controller.signal })
  await both.promise
  controller.abort()
  holds[1]!.resolve()
  await new Promise(resolve => setTimeout(resolve, 0))
  holds[0]!.resolve()
  await expect(running).rejects.toMatchObject({ code: 'EMBEDDING_ABORTED' })
  expect(trace).toEqual([
    'begin 0', 'send 0', 'begin 1', 'send 1', 'reply 1', 'end 1 success',
    'reply 0', 'end 0 success', 'end aborted 2',
  ])
})

it('captures provider counters in dispatch order after both writes, retaining advisory identities', async () => {
  const trace: string[] = []
  const warning = { code: 'input-truncated' as const, message: 'provider', itemIndexes: [0] }
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  vi.spyOn(adapter, 'embedBatch').mockImplementation(async request => {
    const index = request.items[0]!.index
    return {
      vectors: [{ index, values: [index, 0] }], warnings: [warning],
      usage: {
        get inputTokens() { trace.push('input ' + index); return 1 },
        get totalTokens() { trace.push('total ' + index); return 1 },
      },
    }
  })
  const handle = createEmbeddingModelHandle({
    operations, adapter,
    options: { ...common, concurrency: 1, batchLimits: { maxItems: 1 }, cache: { scope: 'tenant', store: {
      get() { throw new Error('cache offline') },
      set(_, entry) { trace.push('set ' + entry.values[0]); throw new Error('cache offline') },
    } } },
  })
  const result = await handle.embedMany({ purpose, values: ['abc', 'xyz'] })
  expect(trace).toEqual(['set 0', 'set 1', 'input 0', 'total 0', 'input 1', 'total 1'])
  expect(result.warnings[1]).toBe(warning)
  expect(Object.isFrozen(warning)).toBe(false)
  expect(Object.isFrozen(result.usage.tokens)).toBe(true)
  expect(Object.keys(result.usage)).toEqual([
    'status', 'tokens', 'batches', 'batchesWithUsage', 'providerAttempts', 'inputsFromCache', 'inputsFromProvider',
  ])
})
