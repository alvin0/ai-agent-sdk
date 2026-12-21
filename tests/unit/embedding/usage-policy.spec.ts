import { expect, it } from 'vitest'
import { createAgentRuntime, MODEL_ERROR_CODES, ModelError, resolveRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import {
  EmbeddingAdapter, type EmbeddingBatchRequest, type EmbeddingBatchResult, type EmbeddingCacheEntry,
} from '@alvin0/ai-agent-sdk-core/embedding'
import { defineEmbeddingProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { aggregateEmbeddingUsage } from '../../../packages/core/src/composition/embedding/usage.ts'
import { validateEmbeddingUsage } from '../../../packages/core/src/embedding/usage.ts'

it.each([
  [1.5, false],
  [Number.NaN, false],
  [Number.NEGATIVE_INFINITY, false],
  [Number.POSITIVE_INFINITY, true],
  [-1, false],
  [Number.MAX_SAFE_INTEGER + 1, true],
] as const)('classifies totalTokens=%s alongside a valid input bucket', (totalTokens, overflow) => {
  expect(validateEmbeddingUsage({ inputTokens: -0, totalTokens })).toStrictEqual({
    reported: { inputTokens: -0 }, invalidFields: ['totalTokens'], complete: false, overflow,
  })
})

it('keeps the original left-to-right rounding of cumulative safe counters and attempts', () => {
  const max = Number.MAX_SAFE_INTEGER
  const batches = [
    { itemIndexes: [0, 0, -1], attempts: max, usage: { inputTokens: max, totalTokens: max } },
    { itemIndexes: [1, 4], attempts: 2, usage: { inputTokens: 2, totalTokens: 2 } },
    { itemIndexes: [1, 2, 2], attempts: 2, usage: { inputTokens: 2, totalTokens: 4 } },
  ]
  expect(aggregateEmbeddingUsage({ inputCount: 4, batches })).toStrictEqual({
    report: {
      status: 'complete', tokens: { inputTokens: 9_007_199_254_740_994, totalTokens: 9_007_199_254_740_996 },
      batches: 3, batchesWithUsage: 3, providerAttempts: 9_007_199_254_740_994,
      inputsFromCache: 1, inputsFromProvider: 3,
    },
    warnings: [],
  })
})

it('preserves getter order and each warning index snapshot before reading inputs a second time', () => {
  const seen: string[] = []
  const sparseIndexes = new Array<number>(3)
  sparseIndexes[0] = 2
  sparseIndexes[2] = 2
  let usageReads = 0
  let inputCountReads = 0
  let attemptsReads = 0
  let indexReads = 0
  const evidence = {
    get attempts() { seen.push('attempts'); return ++attemptsReads },
    get usage() {
      seen.push('usage')
      if (++usageReads === 1) return {}
      if (usageReads === 3) return undefined
      return {
        get inputTokens() { seen.push('inputTokens'); return 7 },
        get totalTokens(): never { seen.push('totalTokens'); throw new Error('unreadable total') },
      }
    },
    get itemIndexes() {
      seen.push('indexes')
      return ++indexReads === 1 ? sparseIndexes : [3, 3, -1, 10]
    },
  }
  const nextEvidence = {
    attempts: 1,
    get usage() { seen.push('next.usage'); return { inputTokens: Infinity } },
    get itemIndexes() { seen.push('next.indexes'); return [1] },
  }
  const { report, warnings } = aggregateEmbeddingUsage({
    get inputCount() { seen.push('inputCount'); return ++inputCountReads + 1 },
    batches: [evidence, nextEvidence],
  })
  expect(seen).toEqual([
    'inputCount', 'inputCount', 'inputCount', 'attempts', 'attempts', 'attempts',
    'usage', 'usage', 'inputTokens', 'totalTokens', 'usage', 'indexes',
    'next.usage', 'next.usage', 'next.usage', 'next.indexes', 'indexes', 'next.indexes',
  ])
  expect(report).toStrictEqual({
    status: 'partial', batches: 2, batchesWithUsage: 1, providerAttempts: 4,
    inputsFromCache: 2, inputsFromProvider: 2,
  })
  expect(warnings.map(({ code, itemIndexes }) => [code, itemIndexes])).toStrictEqual([
    ['usage-unreported', [2, undefined, 2]], ['usage-malformed', [1]],
  ])
})

it('keeps a sparse counter array distinct from a sparse batch evidence array', () => {
  expect(validateEmbeddingUsage(Object.assign(new Array<unknown>(2), { inputTokens: 7 }))).toStrictEqual({
    reported: { inputTokens: 7 }, invalidFields: [], complete: true, overflow: false,
  })
  const read = () => { throw new Error('the later attempt getter must remain untouched') }
  const batches = new Array<Parameters<typeof aggregateEmbeddingUsage>[0]['batches'][number]>(2)
  batches[1] = { itemIndexes: [0], get attempts(): never { return read() } }
  expect(() => aggregateEmbeddingUsage({ inputCount: 1, batches })).toThrow(TypeError)
})

const route = 'usage-fixture'
const purpose = 'retrieval-query'

class FixtureAdapter extends EmbeddingAdapter {
  constructor(private readonly send: (request: EmbeddingBatchRequest) => Promise<EmbeddingBatchResult>) { super() }

  override providerRetryPolicy() {
    return resolveRetryPolicy({
      mode: 'normal', maxRetries: 1, backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
    }, 'embedding usage fixture retryPolicy')
  }

  embedBatch(request: EmbeddingBatchRequest): Promise<EmbeddingBatchResult> {
    return this.send(request)
  }
}

function runtimeFor(adapter: FixtureAdapter) {
  return createAgentRuntime({ providers: [defineEmbeddingProviderPlugin({
    id: route, displayName: 'Usage fixture', routes: [route],
    setup(registrar) { registrar.registerEmbeddingAdapter(adapter); return undefined },
  })] })
}

function vectorsFor({ items }: EmbeddingBatchRequest) {
  return items.map(({ index }) => ({ index, values: [index + 1, 2] }))
}

it('publishes retry usage, reports a cache-only embed, and orders mixed batch warnings by input', async () => {
  let dispatched = 0
  let allowMissing!: () => void
  const missingMayFinish = new Promise<void>(resolve => { allowMissing = resolve })
  const adapter = new FixtureAdapter(async request => {
    const first = request.items[0]?.contentParts[0]
    const input = first?.type === 'text' ? first.text : undefined
    dispatched++
    const vectors = vectorsFor(request)
    if (input === 'seed') {
      if (dispatched === 1) throw new ModelError('transient fixture', MODEL_ERROR_CODES.SERVER)
      return { vectors, usage: { inputTokens: 7, totalTokens: 8 } }
    }
    if (input === 'missing') {
      await missingMayFinish
      return { vectors }
    }
    if (input === 'malformed') {
      allowMissing()
      return { vectors, usage: { inputTokens: Infinity } }
    }
    return { vectors, usage: { inputTokens: 5 } }
  })
  const runtime = await runtimeFor(adapter)
  try {
    const data = new Map<string, EmbeddingCacheEntry>()
    const model = runtime.embeddingModel({
      provider: route, model: 'fixture', dimensions: 2, concurrency: 3,
      batchLimits: { maxItems: 1 },
      cache: { scope: route, store: { get: key => data.get(key), set: (key, entry) => { data.set(key, entry) } } },
    })
    const first = await model.embed({ value: 'seed', purpose })
    expect(first.usage).toStrictEqual({
      status: 'complete', tokens: { inputTokens: 7, totalTokens: 8 }, batches: 1, batchesWithUsage: 1,
      providerAttempts: 2, inputsFromCache: 0, inputsFromProvider: 1,
    })
    const cached = await model.embed({ value: 'seed', purpose })
    expect(cached.usage).toStrictEqual({
      status: 'missing', batches: 0, batchesWithUsage: 0,
      providerAttempts: 0, inputsFromCache: 1, inputsFromProvider: 0,
    })
    expect(cached.warnings).toEqual([])
    expect(cached.embedding).toEqual(first.embedding)
    const mixed = await model.embedMany({ values: ['seed', 'missing', 'malformed', 'input-only'], purpose })
    expect(mixed.usage).toStrictEqual({
      status: 'partial', batches: 3, batchesWithUsage: 1,
      providerAttempts: 3, inputsFromCache: 1, inputsFromProvider: 3,
    })
    expect(mixed.warnings.map(({ code, itemIndexes }) => [code, itemIndexes])).toEqual([
      ['usage-unreported', [1]], ['usage-malformed', [2]],
    ])
    expect(mixed.embeddings).toEqual([[1, 2], [2, 2], [3, 2], [4, 2]])
    expect(dispatched).toBe(5)
  } finally {
    await runtime.close()
  }
})

it('rejects duplicate provider vector indexes after the attempt observes usage', async () => {
  let usageReads = 0
  const runtime = await runtimeFor(new FixtureAdapter(async request => ({
    vectors: vectorsFor(request).map(vector => ({ ...vector, index: 0 })),
    get usage() { usageReads++; return { inputTokens: 3 } },
  })))
  try {
    const model = runtime.embeddingModel({ provider: route, model: 'fixture', dimensions: 2 })
    await expect(model.embedMany({ values: ['left', 'right'], purpose }))
      .rejects.toMatchObject({ code: 'EMBEDDING_VECTOR_INDEX_INVALID' })
    expect(usageReads).toBe(2)
  } finally {
    await runtime.close()
  }
})

it.each([true, false])('keeps cumulative token rounding and total coverage across batches (last total: %s)',
  async lastTotal => {
    const max = Number.MAX_SAFE_INTEGER
    const batchSize = 8
    const lastBatchIndex = 1024
    const values = Array.from({ length: lastBatchIndex + 1 }, (_, index) => 'counter fixture ' + index)
    const adapter = new FixtureAdapter(async request => {
      const index = request.items[0]?.index
      let inputTokens = index === 0 ? max : 0
      if (index === lastBatchIndex - batchSize || index === lastBatchIndex) inputTokens = 2
      const usage = index === lastBatchIndex && !lastTotal
        ? { inputTokens } : { inputTokens, totalTokens: index === lastBatchIndex ? 4 : inputTokens }
      return { vectors: vectorsFor(request), usage }
    })
    const runtime = await runtimeFor(adapter)
    try {
      const model = runtime.embeddingModel({
        provider: route, model: 'fixture', dimensions: 2, batchLimits: { maxItems: batchSize },
      })
      const result = await model.embedMany({ values, purpose })
      expect(result.usage).toStrictEqual({
        status: 'complete', batches: 129, batchesWithUsage: 129, providerAttempts: 129,
        inputsFromCache: 0, inputsFromProvider: values.length,
        tokens: lastTotal
          ? { inputTokens: 9_007_199_254_740_994, totalTokens: 9_007_199_254_740_996 }
          : { inputTokens: 9_007_199_254_740_994 },
      })
      expect(result.warnings).toEqual([])
    } finally {
      await runtime.close()
    }
  },
)

it('reads purpose before the payload, then signal and expectedSpace once as in 65bdc1d', async () => {
  const runtime = await runtimeFor(new FixtureAdapter(async request => ({ vectors: vectorsFor(request) })))
  try {
    const model = runtime.embeddingModel({ provider: route, model: 'fixture', dimensions: 2 })
    const trace: string[] = []
    const input = new Proxy({ purpose, value: 'a', values: ['a', 'b'] } as const, {
      get(target, key, receiver) {
        trace.push(String(key))
        return Reflect.get(target, key, receiver) as unknown
      },
    })
    await model.embedMany(input)
    expect(trace.splice(0)).toEqual(['purpose', 'values', 'signal', 'expectedSpace'])
    await model.embed(input)
    expect(trace).toEqual(['purpose', 'value', 'signal', 'expectedSpace'])
  } finally {
    await runtime.close()
  }
})
