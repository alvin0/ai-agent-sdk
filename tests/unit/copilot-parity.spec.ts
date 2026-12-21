import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { exchangeCopilotToken, discoverCopilotModels, resolveCopilotCatalogLimits,
  createCopilotEndpointRouter, shouldExchange, toChatCompletionsDialect, toResponsesDialect,
  COPILOT_BASE_URL, COPILOT_DEFAULT_DIALECT } from '../../packages/provider-copilot/src/index.ts'

import { openAiEmbeddingAdapter } from '../../packages/provider-openai/src/embedding.ts'

const fixture = new URL('../fixtures/parity/copilot/provider.json', import.meta.url)
const catalog = {
  data: [
    { id: 'gpt-5-a', name: 'A', capabilities: { type: 'chat', supports: { responses: false, vision: true },
      limits: { max_context_window_tokens: 64000, max_output_tokens: 4096 } } },
    { id: 'other', supported_endpoints: ['/responses'], capabilities: { type: 'chat' } },
    { id: 'text-embedding-3-small', capabilities: { type: 'embeddings', family: 'embedding',
      supports: { dimensions: false }, limits: { max_inputs: 64, max_context_window_tokens: 8192 } } },
    { id: 'unknown', capabilities: { type: 'image' } }, null,
  ],
}
const exchange = { token: 'offline-api-fixture', expires_at: 1900.5, refresh_in: 15, endpoints: { api: 'https://example.invalid' } }
const settings = { overrides: { 'gpt-5-a': 'responses' }, prefixes: ['CoDeX-', 'gpt-5', ''] } as const

it('replays the TypeScript Copilot provider recording', async () => {
  const requests: unknown[] = []
  const fetch: typeof globalThis.fetch = async (url, init) => {
    const path = new URL(String(url)).pathname
    requests.push({ path, method: init?.method, headers: Object.fromEntries(new Headers(init?.headers)),
      redirect: init?.redirect })
    const response = Response.json(path === '/models' ? catalog : exchange)
    // The packed standards fixture supplies a header lookup without an iterator.
    Object.defineProperty(response, 'headers', { value: { get: response.headers.get.bind(response.headers) } })
    return response
  }
  const api = await exchangeCopilotToken({ token: 'offline-github-fixture' }, { fetch })
  const limits = resolveCopilotCatalogLimits()
  const snapshot = await discoverCopilotModels({
    provider: 'copilot', baseUrl: new URL('https://example.invalid'), headers: { 'editor-version': 'fixture' },
    signal: new AbortController().signal,
  }, limits, fetch)
  const router = createCopilotEndpointRouter(settings)
  router.learn(snapshot.generation)
  router.decide('CODEX-on-demand')
  router.decide('unclassified')
  const decisions = router.snapshot()
  const now = [1_600_499, 1_600_500]
  const dialect = { ...COPILOT_DEFAULT_DIALECT, reasoningSummary: 'none' as const, promptCacheKey: 'fixture' }
  const actual = {
    catalog, exchange, settings, now, dialect, requests, api, limits, snapshot, decisions,
    refresh: now.map(time => shouldExchange(api, time)),
    responsesDialect: toResponsesDialect(dialect),
    chatDialect: toChatCompletionsDialect(dialect),
  }
  expect(JSON.parse(JSON.stringify(actual))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('preserves the benchmark embedding request bytes and positional response mapping', async () => {
  const adapter = openAiEmbeddingAdapter({
    apiKey: 'offline-embedding-fixture',
    baseUrl: COPILOT_BASE_URL,
    fetch: async (url, init) => {
      expect(String(url)).toBe(COPILOT_BASE_URL + '/embeddings')
      expect(init?.body).toBe('{"model":"text-embedding-3-small","input":["one","two"],"encoding_format":"float"}')
      return Response.json({
        data: [{ index: 1, embedding: [0.25, -0.5] }, { index: 0, embedding: [0.125, 1] }],
        usage: { prompt_tokens: 7, total_tokens: 7 },
      })
    },
  })
  const result = await adapter.embedBatch({
    provider: 'copilot',
    model: 'text-embedding-3-small',
    purpose: 'retrieval-document',
    truncation: 'reject',
    items: [
      { index: 11, contentParts: [{ type: 'text', text: 'one' }] },
      { index: 19, contentParts: [{ type: 'text', text: 'two' }] },
    ],
  })
  expect(result.vectors).toEqual([{ index: 19, values: [0.25, -0.5] }, { index: 11, values: [0.125, 1] }])
  expect(result.usage).toEqual({ inputTokens: 7, totalTokens: 7 })
})
