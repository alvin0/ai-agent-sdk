import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { openAiEmbeddingAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { defineCredentialSource } from '@alvin0/ai-agent-sdk-core/provider'
import { createEmbeddingModelHandle } from '../../../packages/core/src/composition/embedding/handle.ts'
import type {
  EmbeddingHandleDependencies, EmbeddingOperationScheduler,
} from '../../../packages/core/src/composition/embedding/handle-types.ts'
import type { EmbeddingCacheEntry } from '../../../packages/core/src/embedding/handle.ts'
import {
  hasEmbeddingUsage, validateEmbeddingUsage, classifyEmbeddingUsageStatus,
} from '../../../packages/core/src/embedding/usage.ts'
import { FakeEmbeddingAdapter } from '../../fixtures/embedding/fake-adapter.ts'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'),
  'embedding_billing.json')
const operations: EmbeddingOperationScheduler = {
  execute: async (_, options, work) => work({
    signal: options.signal ?? new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

async function http() {
  const entries = new Map<string, EmbeddingCacheEntry>()
  const trace: unknown[] = []
  const store = {
    get(key: string) { trace.push({ get: key }); return entries.get(key) },
    set(key: string, entry: EmbeddingCacheEntry) { trace.push({ set: key, entry }); entries.set(key, entry) },
  }
  const apiKey = defineCredentialSource({ id: 'test', resolve() { trace.push('key'); return 'offline' } })
  const adapter = openAiEmbeddingAdapter({ apiKey, fetch: async (_url, init) => {
    trace.push({ request: JSON.parse(String(init?.body)) })
    return Response.json({
      data: [{ index: 1, embedding: [5, 12] }, { index: 0, embedding: [3, 4] }],
      usage: { prompt_tokens: 13, total_tokens: 13 },
    })
  } })
  const options = { provider: 'openai', model: 'text-embedding-3-small', dimensions: 2,
    concurrency: 1, batchLimits: { maxItems: 2 }, cache: { scope: 'http', store } }
  // The packaged adapter and the source harness have separate nominal trace ID brands.
  const model = createEmbeddingModelHandle({
    operations, adapter: adapter as unknown as EmbeddingHandleDependencies['adapter'], options,
  })
  const purpose = 'retrieval-document'
  const first = await model.embedMany({ purpose, values: ['hello', 'é🦋', 'more', 'texts'] })
  const second = await model.embedMany({ purpose, values: ['é🦋', 'hello'] })
  return { trace, first, second }
}

function setup() {
  const rows = new Map<string, EmbeddingCacheEntry>()
  const trace: unknown[] = []
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  vi.spyOn(adapter, 'embedBatch').mockImplementation(async batch => {
    const vectors = batch.items.map(({ index, contentParts }) => {
      const text = contentParts.map(part => part.text).join('')
      trace.push({ send: text, index })
      return { index, values: [text.length + 0.5, 1.5] }
    })
    const reported = vectors[0]?.values[0] !== 3.5
    return { vectors, ...reported && { usage: { inputTokens: 3, totalTokens: 5 } } }
  })
  const store = {
    get(key: string) { trace.push({ get: key }); return rows.get(key) },
    set(key: string, entry: EmbeddingCacheEntry) { trace.push({ set: key, entry }); rows.set(key, entry) },
  }
  function handle(scope: string) {
    const options = { provider: 'fake', model: 'm', dimensions: 2, concurrency: 1,
      batchLimits: { maxItems: 1 }, cache: { scope, store } }
    return createEmbeddingModelHandle({ operations, adapter, options })
  }
  return { rows, trace, handle }
}

it('records scoped cache invalidation, partial token coverage and the exact physical sends', async () => {
  const { rows, trace, handle } = setup()
  const tenant = handle('tenant')
  const purpose = 'retrieval-query'
  const calls = [
    await tenant.embedMany({ purpose, values: ['a', 'bb'] }),
    await tenant.embedMany({ purpose, values: ['bb', 'a'] }),
    await tenant.embedMany({ purpose, values: ['a', 'ccc', 'dddd'] }),
    await tenant.embedMany({ purpose, values: ['a', 'ccc'] }),
    await handle('other').embedMany({ purpose, values: ['a'] }),
    await tenant.embedMany({ purpose: 'retrieval-document', values: ['a'] }),
  ]
  for (const [key, entry] of rows) rows.set(key, { ...entry, values: [999] })
  calls.push(await tenant.embedMany({ purpose, values: ['a'] }))
  for (const [key, entry] of rows) rows.set(key, { ...entry, space: 'obsolete' as typeof entry.space })
  calls.push(await tenant.embedMany({ purpose, values: ['a', 'ccc'] }))
  const counters = [{}, { totalTokens: 1 }, { inputTokens: 0 }, { inputTokens: 4, totalTokens: 3 },
    { inputTokens: 8, totalTokens: 8 }, { inputTokens: 2 ** 53 }, { inputTokens: 4, totalTokens: 2 ** 53 }]
  // Exercise the same malformed provider inputs as the JavaScript caller.
  const validations = counters.map(value => ({ value,
    present: hasEmbeddingUsage(value as Parameters<typeof hasEmbeddingUsage>[0]),
    result: validateEmbeddingUsage(value) }))
  const statuses = [0, 1, 2, 3].map(reported => classifyEmbeddingUsageStatus(2, reported))
  const report = { trace, calls, validations, statuses, http: await http() }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
