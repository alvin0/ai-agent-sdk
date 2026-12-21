import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { createEmbeddingModelHandle } from '../../../packages/core/src/composition/embedding/handle.ts'
import type { EmbeddingOperationScheduler } from '../../../packages/core/src/composition/embedding/handle-types.ts'
import { resolveRetryPolicy } from '../../../packages/core/src/contract/retry-policy.ts'
import type { EmbeddingCacheEntry } from '../../../packages/core/src/embedding/handle.ts'
import { ModelError } from '../../../packages/core/src/errors/model-error.ts'
import { FakeEmbeddingAdapter } from '../../fixtures/embedding/fake-adapter.ts'

const operations: EmbeddingOperationScheduler = {
  execute: async (_, __, work) => work({
    signal: new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

async function record(seed: number) {
  let state = seed
  const next = () => state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0
  const values = Array.from({ length: 7 }, (_, index) => `${index}:${'é'.repeat(next() % 5)}`)
  const maxItems = 1 + next() % 3
  const maxBytes = 5 + next() % 11
  const failAttempt = 1 + next() % 3
  const adapter = new FakeEmbeddingAdapter({
    dimensions: 2, order: 'reversed',
    vectorFor: item => [item.index, item.contentParts[0]!.text.length],
    errorFor: attempt => attempt === failAttempt ? new ModelError('fixture rate limit', 'RATE_LIMIT') : undefined,
  })
  const cache = new Map<string, EmbeddingCacheEntry>()
  const effects: [string, string, boolean][] = []
  const handle = createEmbeddingModelHandle({
    adapter, operations,
    retryPolicy: resolveRetryPolicy({ mode: 'normal', maxRetries: 1, backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 } }, 'parity'),
    options: { provider: 'fake', model: 'composition', dimensions: 2, concurrency: 1,
      batchLimits: { maxItems, maxBytes }, cache: { scope: 'parity', store: {
        async get(key) { effects.push(['get', key, cache.has(key)]); return cache.get(key) },
        async set(key, entry) { effects.push(['set', key, cache.has(key)]); cache.set(key, entry) },
      } } },
  })
  const run = async () => {
    const start = effects.length
    const attempts = adapter.attempts.length
    const { embeddings, usage, warnings } = await handle.embedMany({ purpose: 'retrieval-document', values })
    return { embeddings, usage, warnings, effects: effects.slice(start),
      dispatches: adapter.attempts.slice(attempts).map(attempt => attempt.itemIndexes) }
  }
  return { seed, values, maxItems, maxBytes, failAttempt, runs: [await run(), await run()] }
}

it('replays seeded composition embedding cache and dispatch schedules', async () => {
  const file = new URL('../../fixtures/parity/embedding/composition.json', import.meta.url)
  const actual = await Promise.all([7, 108, 9321].map(record))
  expect(actual).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
