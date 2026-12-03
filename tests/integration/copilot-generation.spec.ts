/**
 * The Copilot generation surface against the real endpoint.
 *
 * Excluded from `npm test` — `vitest.config.ts` excludes `tests/integration/**`,
 * and `vitest.integration.config.ts` includes nothing else — so this file runs only
 * under `npm run test:integration` (Requirement 16.4). It needs a credential from
 * `npm run provider:copilot:login-device`; without one the whole suite SKIPS rather
 * than fails, which is what lets public CI stay green with no secret
 * (Requirement 16.5). The guard is `copilotLive`, resolved in
 * `tests/helpers/copilot-live.ts` from the Node default `Copilot_Credential_Store`.
 *
 * ## The three things only a live call can settle
 *
 * The catalog census checks the disposition of each raw entry. Generation tests
 * default to gpt-6-luna and require a declared endpoint. COPILOT_RESPONSES_MODEL
 * and COPILOT_CHAT_MODEL select approved OpenAI overrides. Set
 * COPILOT_CHAT_NON_OPENAI_MODEL to explicitly exercise a different vendor on chat.
 * Catalog metadata is advisory. Generation success requires an actual stream.
 */

import { beforeAll, describe, expect, it } from 'vitest'
import { BlockAssembler, ModelRegistry, createTextMessage } from '@alvin0/ai-agent-sdk-core'
import type { StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import { copilotAdapter } from '../../packages/provider-copilot/src/adapter.ts'
import type { CopilotDialect } from '../../packages/provider-copilot/src/dual-protocol.ts'
import {
  COPILOT_DEFAULT_MAX_CATALOG_MODELS,
  partitionCopilotCatalog,
  type CopilotCatalogSnapshot,
  type CopilotEndpoint,
} from '../../packages/provider-copilot/src/catalog.ts'
import type { CopilotEndpointDecision } from '../../packages/provider-copilot/src/router.ts'
import { fileCopilotCredentialStore } from '../../packages/auth-node/src/copilot-store.ts'
import {
  copilotLive,
  fetchCopilotCatalogBody,
  liveCopilotApiToken,
} from '../helpers/copilot-live.ts'
import {
  copilotCatalogRows, copilotEndpointPath, selectCopilotLiveModel, type CopilotCatalogRow,
} from '../helpers/copilot-live-models.ts'

const PROVIDER = 'copilot'
const PROMPT = 'Reply with exactly one lowercase word: ping'
/** Short on purpose: this checks a wire contract, not model quality. */
const MAX_TOKENS = 64
const REQUEST_TIMEOUT_MS = 60_000

const KNOWN_CAPABILITY_TYPES: ReadonlySet<string> = new Set(['chat', 'embeddings', 'decisions'])

/** One live catalog read, shared by every test that needs a model id. */
let snapshot: CopilotCatalogSnapshot
let rows: readonly CopilotCatalogRow[]

/** What one live stream produced: the text, the terminal reason, and the routing. */
interface LiveStream {
  readonly text: string
  readonly finish: Extract<StreamChunk, { type: 'finish' }> | undefined
  readonly decisions: readonly CopilotEndpointDecision[]
  readonly generationStatuses: readonly number[]
}

/**
 * Dispatch one short stream with the endpoint for `model` PINNED, and report what
 * came back.
 *
 * The override is the point of the live run: the router's decision order is
 * unit-tested already, and what only a real call adds is that a request forced onto
 * each endpoint is actually dispatchable. The decisions are captured rather than
 * assumed, so the test can confirm the pin — not a prefix guess — chose the endpoint.
 * @param model - the model id to send.
 * @param endpoint - the endpoint to pin it to.
 * @returns the assembled text, the terminal chunk, and every recorded decision.
 */
async function liveStream(
  model: string,
  endpoint: CopilotEndpoint,
  options?: { readonly dialect?: Partial<CopilotDialect>; readonly reasoningEffort?: string },
): Promise<LiveStream> {
  const decisions: CopilotEndpointDecision[] = []
  const generationStatuses: number[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter([PROVIDER], copilotAdapter({
    authStore: fileCopilotCredentialStore(undefined, { cwd: process.cwd(), env: process.env }),
    endpointOverrides: { [model]: endpoint },
    onEndpointDecision: decision => { decisions.push(decision) },
    requestTimeoutMs: REQUEST_TIMEOUT_MS,
    retryPolicy: { mode: 'normal', maxRetries: 0 },
    fetch: generationFetch(endpoint, generationStatuses),
    ...(options?.dialect === undefined ? {} : { dialect: options.dialect }),
  }))
  const assembler = new BlockAssembler()
  let finish: LiveStream['finish']
  for await (const chunk of registry.stream({
    provider: PROVIDER,
    model,
    messages: [createTextMessage(PROMPT)],
    maxTokens: MAX_TOKENS,
    ...(options?.reasoningEffort === undefined ? {} : { reasoningEffort: ReasoningEffortId(options.reasoningEffort) }),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  })) {
    assembler.push(chunk)
    if (chunk.type === 'finish') finish = chunk
  }
  const message = assembler.message({ kind: 'model', provider: PROVIDER, model })
  const text = message.content
    .filter((block): block is Extract<typeof block, { type: 'text' }> => block.type === 'text')
    .map(block => block.text)
    .join('')
  return { text, finish, decisions, generationStatuses }
}

function generationFetch(endpoint: CopilotEndpoint, statuses: number[]): typeof globalThis.fetch {
  let sent = false
  const path = copilotEndpointPath(endpoint)
  return async (input, init) => {
    const url = new URL(input instanceof Request ? input.url : input)
    const method = init?.method ?? (input instanceof Request ? input.method : 'GET')
    if (method !== 'POST' || !['/responses', '/chat/completions'].includes(url.pathname)) {
      return globalThis.fetch(input, init)
    }
    if (url.pathname !== path) throw new Error(`Copilot live fixture expected a generation request to ${path}`)
    if (sent) throw new Error(`Copilot live fixture already sent one ${endpoint} generation request`)
    sent = true
    const response = await globalThis.fetch(input, init)
    statuses.push(response.status)
    return response
  }
}

function assertGenerated(model: string, endpoint: CopilotEndpoint, result: LiveStream): void {
  const { text, finish, decisions, generationStatuses } = result
  expect(decisions).toContainEqual(expect.objectContaining({ model, endpoint, source: 'override' }))
  if (finish?.reason.kind === 'error' || finish?.reason.kind === 'aborted') {
    const { code, status, message } = finish.reason.failure
    const http = status ?? generationStatuses[0] ?? 'unknown'
    const path = copilotEndpointPath(endpoint)
    throw new Error(`${model} ${path} generation ended with ${code} (HTTP ${http}). ${message}`)
  }
  expect(generationStatuses).toEqual([200])
  expect(finish?.type).toBe('finish')
  expect(text.trim().length).toBeGreaterThan(0)
}

beforeAll(async () => {
  if (!copilotLive) return
  const apiToken = await liveCopilotApiToken(AbortSignal.timeout(REQUEST_TIMEOUT_MS))
  const body = await fetchCopilotCatalogBody(apiToken, AbortSignal.timeout(REQUEST_TIMEOUT_MS))
  snapshot = partitionCopilotCatalog(body, COPILOT_DEFAULT_MAX_CATALOG_MODELS)
  rows = copilotCatalogRows(body.data as readonly unknown[])
})

describe.skipIf(!copilotLive)('copilot generation (live)', () => {
  it('accounts for every catalog row without treating decisions as chat or embeddings', () => {
    expect(rows.length).toBeGreaterThan(0)
    const seen = new Set(rows.flatMap(row => row.kind === undefined ? [] : [row.kind]))
    expect([...seen].filter(type => !KNOWN_CAPABILITY_TYPES.has(type))).toEqual([])

    const generationIds = snapshot.generation.map(entry => entry.model.id)
    const embeddingIds = snapshot.embedding.map(entry => entry.id)
    const expectedOmissions = rows.flatMap(row => {
      if (row.id === '') return [{ id: row.id, reason: 'model-id-missing' }]
      if (row.kind === 'chat' || row.kind === 'embeddings') return []
      return [{ id: row.id, reason: 'capability-type-unrecognized' }]
    })
    expect(generationIds).toEqual(rows.filter(row => row.id !== '' && row.kind === 'chat').map(row => row.id))
    expect(embeddingIds).toEqual(rows.filter(row => row.id !== '' && row.kind === 'embeddings').map(row => row.id))
    expect(snapshot.omitted).toEqual(expectedOmissions)
    expect(generationIds.length + embeddingIds.length + snapshot.omitted.length).toBe(rows.length)

    const chat = new Set(generationIds)
    const embedded = new Set(embeddingIds)
    expect(embeddingIds.filter(id => chat.has(id))).toEqual([])
    expect(rows.filter(row => row.kind === 'decisions' && (chat.has(row.id) || embedded.has(row.id)))).toEqual([])
    expect(generationIds.length).toBeGreaterThan(0)
  })

  it('streams real text from a model pinned to /chat/completions', async ctx => {
    const selection = selectCopilotLiveModel(rows, 'chat-completions', process.env)
    if (selection.kind === 'skip') return ctx.skip(selection.reason)
    assertGenerated(selection.model, 'chat-completions', await liveStream(selection.model, 'chat-completions'))
  }, REQUEST_TIMEOUT_MS + 30_000)

  it('recognizes unsupported reasoning_effort on /chat/completions once opted in', async ctx => {
    const selection = selectCopilotLiveModel(rows, 'chat-completions', process.env)
    if (selection.kind === 'skip') return ctx.skip(selection.reason)
    if (selection.supportsLowReasoningEffort !== false) {
      return ctx.skip(`${selection.model} has no catalog declaration ruling out low reasoning effort`)
    }
    const { finish, generationStatuses } = await liveStream(selection.model, 'chat-completions', {
      dialect: { reasoningFormat: 'openai' }, reasoningEffort: 'low',
    })
    expect(generationStatuses).toEqual([400])
    const reason = finish?.reason
    if (reason?.kind !== 'error') throw new Error('Expected a terminal model error for unsupported reasoning effort')
    expect(reason.failure.message).toContain('reasoning_effort')
    expect(reason.failure.message).toContain('does not support reasoning effort')
  }, REQUEST_TIMEOUT_MS + 30_000)

  it('streams real text from a model pinned to /responses', async ctx => {
    const selection = selectCopilotLiveModel(rows, 'responses', process.env)
    if (selection.kind === 'skip') return ctx.skip(selection.reason)
    assertGenerated(selection.model, 'responses', await liveStream(selection.model, 'responses'))
  }, REQUEST_TIMEOUT_MS + 30_000)

  it('reads a future token expiration and any declared API endpoint from a real exchange', async () => {
    const api = await liveCopilotApiToken(AbortSignal.timeout(REQUEST_TIMEOUT_MS))

    // The refresh policy uses the expiration supplied by the exchange.
    expect(Number.isFinite(api.expiresAtMs)).toBe(true)
    expect(api.expiresAtMs).toBeGreaterThan(Date.now())

    // The exchange exposes its optional `endpoints.api` value as diagnostic metadata.
    if (api.declaredApiEndpoint !== undefined) {
      expect(api.declaredApiEndpoint.startsWith('https://')).toBe(true)
    }
  }, REQUEST_TIMEOUT_MS + 30_000)
})
