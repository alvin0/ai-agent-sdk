import { expect, it } from 'vitest'
import { anthropicAdapter } from '@alvin0/ai-agent-sdk-provider-anthropic'
import { geminiAdapter, geminiEmbeddingAdapter } from '@alvin0/ai-agent-sdk-provider-gemini'
import {
  resolveAntigravityProject, serializeAntigravityRequest, translateAntigravityStream,
} from '@alvin0/ai-agent-sdk-provider-antigravity'
import type { EmbeddingBatchRequest } from '@alvin0/ai-agent-sdk-core/embedding'
import type { ProtocolRequest } from '@alvin0/ai-agent-sdk-provider-http'
import anthropic from '../fixtures/parity/provider-anthropic/provider.json'
import gemini from '../fixtures/parity/provider-gemini/provider.json'
import antigravity from '../fixtures/parity/provider-antigravity/provider.json'

function generationFetch(fixture: { request: { response: string } }, captured: unknown[]): typeof fetch {
  return async (url, init) => {
    captured.push({ url: String(url), header: new Headers(init?.headers).get('authorization'),
      body: JSON.parse(String(init?.body)), response: fixture.request.response })
    return new Response(fixture.request.response, { headers: { 'content-type': 'text/event-stream' } })
  }
}

async function collect<T>(stream: AsyncIterable<T>): Promise<T[]> {
  const chunks: T[] = []
  for await (const chunk of stream) chunks.push(chunk)
  return chunks
}

it('replays Anthropic configuration, reasoning catalog and Messages generation', async () => {
  const captured: unknown[] = []
  const adapter = anthropicAdapter({ apiKey: 'fixture', authHeader: 'bearer', thinkingBudgets: anthropic.budgets,
    fetch: generationFetch(anthropic.generation, captured) })
  const options = { provider: 'anthropic', model: 'uncatalogued', messages: [] }
  expect((await adapter.resolveModel(options.provider, options.model)).reasoning).toEqual(anthropic.reasoning)
  expect(await collect(adapter.stream(options))).toEqual(anthropic.generation.chunks)
  expect(captured).toEqual([anthropic.generation.request])
})

it('replays Gemini Interactions generation and embedding batches', async () => {
  const captured: unknown[] = []
  const fixture = gemini.generation
  const adapter = geminiAdapter({ apiKey: 'fixture', authHeader: 'bearer', store: true,
    fetch: generationFetch(fixture, captured) })
  const options = { provider: 'gemini', model: 'gemini-2.5-pro', messages: [] }
  expect(JSON.parse(JSON.stringify(await adapter.resolveModel(options.provider, options.model)))).toEqual(gemini.model)
  expect(await collect(adapter.stream(options))).toEqual(fixture.chunks)
  expect(captured).toEqual([fixture.request])
  let request: unknown
  const embedding = geminiEmbeddingAdapter({ apiKey: 'fixture', models: [{
    id: gemini.batch.model, dimensions: [2, 3], defaultDimensions: 3, compatibilityIdentity: 'fixture',
    purposeHandling: { kind: 'wire-parameter', parameter: 'taskType' },
  }], fetch: async (_, init) => {
    request = JSON.parse(String(init?.body))
    return Response.json(gemini.received.payload, { headers: { 'x-request-id': gemini.received.providerRequestId } })
  } })
  const batch: EmbeddingBatchRequest = { ...gemini.batch, purpose: gemini.batch.purpose as EmbeddingBatchRequest['purpose'],
    truncation: 'reject', items: gemini.batch.items.map(item => ({
      index: item.index, contentParts: item.contentParts.map(part => ({ type: 'text', text: part.text })),
    })),
  }
  expect(await embedding.embedBatch(batch)).toEqual(gemini.response)
  expect(request).toEqual(gemini.request)
})

it('replays Antigravity Cloud Code requests, stream translation and project discovery', async () => {
  expect(serializeAntigravityRequest(antigravity.request as unknown as ProtocolRequest)).toEqual(antigravity.body)
  expect(await collect(translateAntigravityStream((async function* () {
    for (const event of antigravity.events) yield { data: JSON.stringify(event), event: undefined }
  })()))).toEqual(antigravity.chunks)
  const captured: unknown[] = []
  const project = await resolveAntigravityProject('fixture', { baseUrl: 'https://fixture.invalid', projectId: 'hint',
    fetch: async (url, init) => {
      captured.push({ url: new URL(String(url)).pathname, method: init?.method,
        body: JSON.parse(String(init?.body)), authorization: new Headers(init?.headers).get('authorization') })
      return Response.json(antigravity.project.response)
    } })
  expect(project).toBe(antigravity.project.value)
  expect(captured).toEqual(antigravity.project.requests)
})
