import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineCredentialSource } from '@alvin0/ai-agent-sdk-core/provider'
import { openAiEmbeddingAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { geminiEmbeddingAdapter } from '@alvin0/ai-agent-sdk-provider-gemini'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'embedding_http.json')
const items = ['hello', 'é🦋'].map((text, offset) => ({
  index: offset + 7, contentParts: [{ type: 'text' as const, text }],
}))
const values = [[3, 4], [5, 12]]
const data = values.map((embedding, index) => ({ embedding, index })).reverse()
const usage = { prompt_tokens: 13, total_tokens: 13 }

function reason(error: { code: string, message: string, details?: object }) {
  return { code: error.code, message: error.message }
}
async function scenario(gemini: boolean) {
  const sends: unknown[] = []
  const resolutions: number[] = []
  const apiKey = defineCredentialSource({
    id: 'fixture-key',
    resolve() { resolutions.push(sends.length); return 'offline' },
  })
  const replies = [
    { status: 200, body: gemini ? { embeddings: values.map(values => ({ values })) } : { data, usage } },
    { status: 401, body: {} },
    { status: 200, body: gemini ? { embeddings: [] } : { data: [] } },
  ]
  const fetch: typeof globalThis.fetch = async (input, init) => {
    const reply = replies[sends.length]
    if (!reply) throw new Error('unexpected replay')
    const headers = Object.fromEntries(new Headers(init?.headers))
    sends.push({ method: init?.method, url: String(input), headers, body: String(init?.body) })
    return Response.json(reply.body, { status: reply.status, headers: { 'x-request-id': 'offline-42' } })
  }
  const provider = gemini ? 'gemini-embedding' : 'openai'
  const model = gemini ? 'gemini-embedding-001' : 'text-embedding-3-small'
  const options = { fetch, apiKey, headers: { 'x-test': 'fixture' } }
  const adapter = gemini ? geminiEmbeddingAdapter(options) : openAiEmbeddingAdapter({
    ...options, organization: 'offline-org', project: 'offline-project',
  })
  const responses = []
  for (const purpose of ['retrieval-document', 'retrieval-query', 'retrieval-document'] as const) {
    const request = { model, provider, items, purpose, dimensions: 2, truncation: 'reject' as const }
    responses.push(await adapter.embedBatch(request).catch(reason))
  }
  const truncation = await adapter.embedBatch({ model, provider, items, purpose: 'retrieval-query',
    dimensions: 2, truncation: 'allow' }).catch(reason)
  expect(sends).toHaveLength(replies.length)
  return { provider, model, sends, resolutions, replies, responses, truncation }
}

it('compares HTTP embedding batches, refusals, malformed results and preflight truncation', async () => {
  const report = { items, openai: await scenario(false), gemini: await scenario(true) }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
