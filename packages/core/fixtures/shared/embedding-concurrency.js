import { EmbeddingAdapter } from '@alvin0/ai-agent-sdk-core/embedding'
import { defineEmbeddingProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'

/** Exercise a public embedding plugin whose second batch finishes before its first. */
export async function assertEmbeddingConcurrency(sdk) {
  const started = [], finished = []
  let releaseFirst
  const first = new Promise(resolve => { releaseFirst = resolve })
  class Adapter extends EmbeddingAdapter {
    async embedBatch(batch) {
      const indexes = batch.items.map(item => item.index)
      started.push(indexes)
      if (indexes[0] === 0) await first
      finished.push(indexes[0])
      if (indexes[0] === 2) releaseFirst()
      return { vectors: indexes.map(index => ({ index, values: [index, index + 1] })).reverse() }
    }
  }
  const provider = defineEmbeddingProviderPlugin({
    id: 'embedding-fixture', displayName: 'Embedding fixture', routes: ['embedding-fixture'],
    setup(registrar) { registrar.registerEmbeddingAdapter(new Adapter()) },
  })
  const runtime = await sdk.createAgentRuntime({ providers: [provider] })
  const deadline = setTimeout(releaseFirst, 5_000)
  try {
    const model = runtime.embeddingModel({ provider: 'embedding-fixture', model: 'local',
      batchLimits: { maxItems: 2 }, concurrency: 2 })
    const result = await model.embedMany({ values: ['a', 'b', 'c', 'd', 'e'], purpose: 'retrieval-document' })
    if (JSON.stringify(started) !== '[[0,1],[2,3],[4]]' || finished[0] !== 2
      || JSON.stringify(result.embeddings) !== '[[0,1],[1,2],[2,3],[3,4],[4,5]]') {
      throw new Error('Packed embedding batch dispatch or public vector ordering changed')
    }
  } finally {
    clearTimeout(deadline)
    releaseFirst()
    await runtime.close()
  }
}
