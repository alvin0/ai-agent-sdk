import { createEmbeddingModelHandle, type EmbeddingHandleDependencies } from '../../../../packages/core/src/composition/embedding/handle.ts'
import { createEmbeddingRetryLedger } from '../../../../packages/core/src/composition/embedding/retry.ts'
import { EmbeddingError } from '../../../../packages/core/src/embedding/errors.ts'
import type { EmbeddingBatchRequest } from '../../../../packages/core/src/embedding/request.ts'
import { FakeEmbeddingAdapter } from '../../embedding/fake-adapter.ts'

export async function recordEmbeddingCompositionCall(): Promise<unknown> {
  const original = new EmbeddingError('provider vector rejected', 'EMBEDDING_RESPONSE_MALFORMED')
  const ledger = createEmbeddingRetryLedger({ async embedBatch() { throw original } })
  const request: EmbeddingBatchRequest = {
    provider: 'fixture', model: 'fixture-model', purpose: 'retrieval-query', truncation: 'reject',
    items: [{ index: 4, contentParts: [{ type: 'text', text: 'query' }] }],
  }
  const failure = await ledger.dispatch(2, request)
  const used = ledger.states().get(2)

  const delivered = new Set<readonly number[]>()
  class Adapter extends FakeEmbeddingAdapter {
    override async embedBatch(...args: Parameters<FakeEmbeddingAdapter['embedBatch']>) {
      const result = await super.embedBatch(...args)
      for (const vector of result.vectors) delivered.add(vector.values)
      return result
    }
  }
  const adapter = new Adapter({ dimensions: 2, order: 'reversed',
    vectorFor: item => [item.index, 0.5] })
  const operations: EmbeddingHandleDependencies['operations'] = {
    async execute(_kind, options, work) {
      return work({ signal: options.signal ?? new AbortController().signal,
        whenSealed: new Promise(() => {}), publish: commit => { commit(); return true }, settle() {} })
    },
  }
  const handle = createEmbeddingModelHandle({ adapter, operations, options: {
    provider: 'fixture', model: 'fixture-model', dimensions: 2,
  } })
  const result = await handle.embedMany({ purpose: 'retrieval-query', values: ['one', 'two', 'three'] })
  return {
    retry: {
      phase: failure.state.phase, original: failure.state.phase === 'failed' && failure.state.error === original,
      itemIndexes: failure.itemIndexes, records: failure.attemptRecords, sameState: used === ledger.stateOf(2),
    },
    result: {
      embeddings: result.embeddings, space: result.space, usage: result.usage, warnings: result.warnings,
      frozen: Object.isFrozen(result) && Object.isFrozen(result.embeddings),
      retained: result.embeddings.every(vector => delivered.has(vector)),
    },
  }
}
