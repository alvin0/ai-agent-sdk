import { openAiEmbeddingAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import type { EmbeddingBatchRequest } from '@alvin0/ai-agent-sdk-core/embedding'

export const batch = {
  provider: 'openai', model: 'text-embedding-3-small', dimensions: 2,
  purpose: 'retrieval-document', truncation: 'reject',
  items: [
    { index: 7, contentParts: [{ type: 'text', text: 'café' }, { type: 'text', text: ' ☕' }] },
    { index: 3, contentParts: [{ type: 'text', text: '東京' }] },
  ],
} satisfies EmbeddingBatchRequest

export const response = {
  data: [{ index: 1, embedding: [0.25, -0.75] }, { index: 0, embedding: [0.125, 0.0625] }],
  usage: { prompt_tokens: 8, total_tokens: 8 },
}

export async function replayEmbedding() {
  const requests: { url: string; body: string }[] = []
  const adapter = openAiEmbeddingAdapter({
    apiKey: 'test-fixture', models: [{ id: batch.model, dimensions: [2], compatibilityIdentity: 'test' }],
    fetch: async (url, init) => {
      requests.push({ url: String(url), body: String(init?.body) })
      return Response.json(response, { headers: { 'x-request-id': 'embedding-parity' } })
    },
  })
  return JSON.parse(JSON.stringify({ batch, response, result: await adapter.embedBatch(batch), requests }))
}
