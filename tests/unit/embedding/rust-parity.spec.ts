import { expect, it } from 'vitest'
import { createEmbeddingRetryLedger } from '../../../packages/core/src/composition/embedding/retry.ts'
import { resolveRetryPolicy } from '../../../packages/core/src/contract/retry-policy.ts'
import { ModelError } from '../../../packages/core/src/errors/model-error.ts'
import { createEmbeddingModelHandle } from '../../../packages/core/src/composition/embedding/handle.ts'
import type { EmbeddingOperationScheduler } from '../../../packages/core/src/composition/embedding/handle-types.ts'
import { FakeEmbeddingAdapter } from '../../fixtures/embedding/fake-adapter.ts'
import cases from '../../fixtures/parity/embedding/batches.json'
import retries from '../../fixtures/parity/embedding/retry.json'

const operations: EmbeddingOperationScheduler = {
  execute: async (_, __, work) => work({
    signal: new AbortController().signal,
    whenSealed: new Promise(() => {}),
    publish(commit) { commit(); return true },
    settle() {},
  }),
}

it.each(cases)('replays the TypeScript embedding fixture for $name', async scenario => {
  const adapter = new FakeEmbeddingAdapter({
    dimensions: 2, order: 'reversed', usage: scenario.usage as 'reported' | 'absent' | 'inconsistent',
  })
  const handle = createEmbeddingModelHandle({
    operations, adapter,
    options: {
      provider: 'fake', model: 'parity', dimensions: 2, concurrency: 2,
      batchLimits: { maxItems: scenario.maxItems, maxBytes: scenario.maxBytes },
    },
  })
  const result = await handle.embedMany({ purpose: 'retrieval-document', values: scenario.values })
  expect(adapter.attempts.map(({ itemIndexes }) => itemIndexes)).toEqual(scenario.batches)
  expect(result.embeddings).toEqual(scenario.vectors)
  expect(result.usage).toEqual(scenario.usageReport)
  expect(result.warnings).toEqual(scenario.warnings)
})

it('keeps default byte and token boundaries across measurement batches and split surrogate pairs', async () => {
  const inputs = ['plain', 'é', '🧪', '\ud800', '\udfff', 'x']
  const values = Array.from({ length: 390 }, (_, index) => {
    const first = inputs[index % inputs.length]!
    const second = inputs[Math.floor(index / inputs.length) % inputs.length]!
    return [{ type: 'text' as const, text: first }, { type: 'text' as const, text: second }]
  })
  const expected: number[][] = []
  const encoder = new TextEncoder()
  let batch: number[] = []
  let bytes = 0
  let tokens = 0
  for (const [index, parts] of values.entries()) {
    const size = encoder.encode(parts.map(part => part.text).join('')).length
    const estimate = Math.ceil(size / 4)
    if (batch.length && (batch.length === 19 || bytes + size > 49 || tokens + estimate > 12)) {
      expected.push(batch)
      batch = []
      bytes = 0
      tokens = 0
    }
    batch.push(index)
    bytes += size
    tokens += estimate
  }
  expected.push(batch)
  const adapter = new FakeEmbeddingAdapter({ dimensions: 2 })
  const handle = createEmbeddingModelHandle({
    operations, adapter,
    options: {
      provider: 'fake', model: 'parity', dimensions: 2, concurrency: 1,
      batchLimits: { maxItems: 19, maxBytes: 49, maxTokens: 12 },
    },
  })
  await handle.embedMany({ purpose: 'retrieval-document', values })
  expect(adapter.attempts.map(({ itemIndexes }) => itemIndexes)).toEqual(expected)
})

it.each(retries)('replays the TypeScript retry fixture for $name', async scenario => {
  let attempts = 0
  const delays: number[] = []
  const error = new ModelError('fixture failure', scenario.code, {
    ...(scenario.retryAfter === undefined ? {} : { providerRetryAfterMs: scenario.retryAfter }),
  })
  const ledger = createEmbeddingRetryLedger({
    async embedBatch() {
      if (++attempts === 1) throw error
      return { vectors: [{ index: 0, values: [1, 2] }] }
    },
  }, {
    policy: resolveRetryPolicy({ ...scenario.options, mode: 'normal' }, 'embedding fixture'),
    random: () => 0.25,
    sleep: async delay => { delays.push(delay); return true },
  })
  const outcome = await ledger.dispatch(0, {
    provider: 'fake', model: 'parity', purpose: 'retrieval-query', truncation: 'reject',
    items: [{ index: 0, contentParts: [{ type: 'text', text: 'fixture' }] }],
  })
  expect(attempts).toEqual(scenario.attempts)
  expect(delays).toEqual(scenario.delays)
  expect(outcome.attemptRecords).toEqual(scenario.records)
  expect(outcome.state.phase).toEqual(scenario.phase)
  if (outcome.state.phase === 'failed') {
    expect(outcome.state.error.cause).toBe(error)
    expect(outcome.state.retryable).toEqual(scenario.retryable)
    expect(outcome.state.dispatch).toEqual(scenario.dispatch)
  }
})
