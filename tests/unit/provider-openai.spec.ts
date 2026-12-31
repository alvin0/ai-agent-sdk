import { describe, expect, it, vi } from 'vitest'
import { createAgentRuntime, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import {
  OPENAI_BASE_URL,
  openAiAdapter,
  openAiPlugin,
} from '@alvin0/ai-agent-sdk-provider-openai'
import './provider-openai-wires.ts'
import { runProviderConformanceSuite } from '@alvin0/ai-agent-sdk-testkit'
import { officialProviderConformanceFixture } from './fixtures/official-provider-conformance.ts'

const RESPONSES_TEXT = [
  'data: {"type":"response.created","response":{"id":"r1"}}',
  'data: {"type":"response.output_item.added","item":{"id":"i1","type":"message"}}',
  'data: {"type":"response.output_text.delta","item_id":"i1","delta":"ok"}',
  'data: {"type":"response.output_item.done","item":{"id":"i1","type":"message",' +
    '"content":[{"type":"output_text","text":"ok"}]}}',
]

const openAiConformance = officialProviderConformanceFixture({
  family: 'openai',
  model: 'gpt-conformance',
  completeFrames: [...RESPONSES_TEXT,
    'data: {"type":"response.completed","response":{"id":"r1",' +
      '"usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}}'],
  missingUsageFrames: [...RESPONSES_TEXT,
    'data: {"type":"response.completed","response":{"id":"r1"}}'],
  malformedUsageFrames: [...RESPONSES_TEXT,
    'data: {"type":"response.completed","response":{"id":"r1",' +
      '"usage":{"input_tokens":3,"output_tokens":2,"total_tokens":1}}}'],
  createAdapter: input => openAiAdapter({ apiKey: 'private-openai-key', ...input }),
})

describe('Universal OpenAI provider plugin', () => {
  it('reads a mixed catalog once and resolves both wires in the order of 0.1.19', async () => {
    const reads: string[] = []
    const adapter = openAiAdapter({
      get apiKey() { reads.push('credential'); return 'offline' },
      get models() {
        reads.push('catalog')
        return [
          { get id() { reads.push('first'); return 'a' }, api: 'responses' as const },
          { get id() { reads.push('second'); return 'b' }, api: 'chat-completions' as const },
        ]
      },
      fetch: () => { throw new Error('unexpected network') },
    })
    const snapshot = [...reads]
    expect(snapshot).toEqual([
      'catalog', 'first', 'second', 'credential', 'first', 'first', 'credential', 'second', 'second',
    ])
    expect((await adapter.listModels('offline')).map(row => row.id).sort()).toEqual(['a', 'b'])
    expect(reads).toEqual(snapshot)
  })

  it('passes the reusable provider conformance contract', async () => {
    await expect(runProviderConformanceSuite(openAiConformance, { caseTimeoutMs: 1_000 }))
      .resolves.toMatchObject({ status: 'passed', passed: 19, failed: 0 })
  })

  it('requires injection and constructs without resolving credentials or dispatching', () => {
    let resolutions = 0
    const adapter = openAiAdapter({ apiKey: () => { resolutions++; return 'injected-key' } })
    expect(adapter.providerInfo('openai')).toEqual({ id: 'openai', name: 'OpenAI' })
    expect(OPENAI_BASE_URL).toBe('https://api.openai.com/v1')
    expect(resolutions).toBe(0)
  })

  it('lets `displayName` name a compatible gateway in diagnostics instead of "OpenAI"', () => {
    const adapter = openAiAdapter({ apiKey: 'key', displayName: 'DeepSeek' })
    expect(adapter.providerInfo('deepseek')).toEqual({ id: 'deepseek', name: 'DeepSeek' })
  })

  it('installs preferred custom aliases transactionally', async () => {
    const plugin = openAiPlugin({
      apiKey: 'injected-key',
      routes: ['openai', 'compatible-gateway'],
    })
    expect(plugin).toMatchObject({
      kind: 'model-provider-plugin', id: 'openai', family: 'openai',
      routes: ['openai', 'compatible-gateway'],
    })
    const runtime = await createAgentRuntime({ providers: [plugin] })
    expect(runtime.providers().map(provider => provider.route)).toEqual([
      'openai', 'compatible-gateway',
    ])
    await runtime.close()
  })

  it('creates independent composable instances with route-scoped model defaults', async () => {
    const first = openAiPlugin({
      id: 'openai-team-a',
      apiKey: 'team-a-key',
      defaultModel: 'model-a',
    })
    const second = openAiPlugin({
      id: 'openai-team-b',
      apiKey: 'team-b-key',
      defaultModel: { provider: 'openai-team-b', id: 'model-b' },
    })
    expect(first).toMatchObject({
      kind: 'model-provider-plugin', apiVersion: 1, id: 'openai-team-a',
      family: 'openai', routes: ['openai-team-a'],
      defaultModel: { provider: 'openai-team-a', id: 'model-a' },
    })

    const runtime = await createAgentRuntime({ providers: [first, second] })
    try {
      expect(runtime.providers()).toEqual([
        expect.objectContaining({
          route: 'openai-team-a', pluginId: 'openai-team-a', family: 'openai',
          defaultModel: { provider: 'openai-team-a', id: 'model-a' },
        }),
        expect.objectContaining({
          route: 'openai-team-b', pluginId: 'openai-team-b', family: 'openai',
          defaultModel: { provider: 'openai-team-b', id: 'model-b' },
        }),
      ])
    } finally {
      await runtime.close()
    }
  })

  it('speaks Chat Completions instead of Responses when `api: "chat-completions"`', async () => {
    let requestedUrl = ''
    let requestedBody: Record<string, unknown> | undefined
    const fetch = vi.fn(async (input: string | URL | Request, init?: RequestInit) => {
      requestedUrl = String(input)
      requestedBody = JSON.parse(String(init?.body)) as Record<string, unknown>
      const frames = [
        'data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"ok"}}]}',
        'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}',
        'data: [DONE]',
      ].join('\n\n')
      return new Response(`${frames}\n\n`, {
        status: 200, headers: { 'content-type': 'text/event-stream' },
      })
    })
    const adapter = openAiAdapter({
      apiKey: 'private-openai-key',
      baseUrl: 'https://compatible-gateway.invalid/v1',
      api: 'chat-completions',
      fetch,
    })
    const chunks: unknown[] = []
    for await (const chunk of adapter.stream({
      provider: 'openai', model: 'compatible-model', messages: [], reasoningEffort: ReasoningEffortId('high'),
    })) chunks.push(chunk)
    expect(requestedUrl).toBe('https://compatible-gateway.invalid/v1/chat/completions')
    expect(requestedBody?.model).toBe('compatible-model')
    expect(requestedBody?.reasoning_effort).toBe('high')
    expect(requestedBody?.messages).toBeInstanceOf(Array)
    expect(chunks.at(-1)).toEqual({ type: 'finish', reason: { kind: 'stop' } })
  })

  it('lets `compat` override the Chat Completions defaults', async () => {
    let requestedBody: Record<string, unknown> | undefined
    const fetch = vi.fn(async (_input: string | URL | Request, init?: RequestInit) => {
      requestedBody = JSON.parse(String(init?.body)) as Record<string, unknown>
      return new Response('data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n', {
        status: 200, headers: { 'content-type': 'text/event-stream' },
      })
    })
    const adapter = openAiAdapter({
      apiKey: 'private-openai-key',
      baseUrl: 'https://deepseek-like.invalid/v1',
      api: 'chat-completions',
      compat: { reasoningFormat: 'deepseek', maxTokensField: 'max_completion_tokens' },
      fetch,
    })
    for await (const _chunk of adapter.stream({
      provider: 'openai', model: 'deepseek-model', messages: [], reasoningEffort: ReasoningEffortId('off'),
    })) { /* drain */ }
    expect(requestedBody?.thinking).toEqual({ type: 'disabled' })
    expect(requestedBody?.reasoning_effort).toBeUndefined()
  })

  it('snapshots the full `compat` combination, every field at once, onto one Chat Completions request', async () => {
    let requestedBody: Record<string, unknown> | undefined
    const fetch = vi.fn(async (_input: string | URL | Request, init?: RequestInit) => {
      requestedBody = JSON.parse(String(init?.body)) as Record<string, unknown>
      return new Response('data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n', {
        status: 200, headers: { 'content-type': 'text/event-stream' },
      })
    })
    const adapter = openAiAdapter({
      apiKey: 'private-openai-key',
      baseUrl: 'https://compat-matrix.invalid/v1',
      api: 'chat-completions',
      compat: {
        reasoningFormat: 'deepseek',
        maxTokensField: 'max_completion_tokens',
        systemRole: 'developer',
        structuredOutputs: 'json-object',
        tools: true,
        parallelToolCalls: true,
        streamUsage: false,
        stop: true,
        seed: true,
        promptCacheKey: 'session-42',
      },
      fetch,
    })
    for await (const _chunk of adapter.stream({
      provider: 'openai', model: 'compat-matrix-model',
      messages: [], system: 'Be terse.',
      reasoningEffort: ReasoningEffortId('high'),
      maxTokens: 512,
      stop: ['STOP'],
      outputFormat: { type: 'json_schema', name: 'answer', schema: { type: 'object' } },
      tools: [{ name: 'lookup', description: 'Look something up.', parameters: { type: 'object' } }],
    })) { /* drain */ }
    if (!requestedBody) throw Error('Expected one Chat Completions request')
    // reasoningFormat: 'deepseek' — non-'off' effort sends both fields.
    expect(requestedBody.thinking).toEqual({ type: 'enabled' })
    expect(requestedBody.reasoning_effort).toBe('high')
    // maxTokensField: 'max_completion_tokens', not the default `max_tokens`.
    expect(requestedBody.max_completion_tokens).toBe(512)
    expect(requestedBody.max_tokens).toBeUndefined()
    // systemRole: 'developer', not the default `system`.
    expect((requestedBody.messages as Array<{ role: string }>)?.[0]?.role).toBe('developer')
    // structuredOutputs: 'json-object' downgrades the caller's schema request
    // to bare JSON mode instead of the default full-schema `'json-schema'`.
    expect(requestedBody.response_format).toEqual({ type: 'json_object' })
    // tools: true + parallelToolCalls: true.
    expect(requestedBody.tools).toBeInstanceOf(Array)
    expect(requestedBody.parallel_tool_calls).toBe(true)
    // streamUsage: false overrides the protocol default (`true`).
    expect(requestedBody.stream_options).toBeUndefined()
    // stop: true, promptCacheKey passed through. `seed: true` has no effect yet
    // — `GenerateOptions` has no seed source, so `dialect.seed` never reaches
    // the wire regardless (see serialize.ts's comment on the flag).
    expect(requestedBody.stop).toEqual(['STOP'])
    expect(requestedBody.seed).toBeUndefined()
    expect(requestedBody.prompt_cache_key).toBe('session-42')
  })

  it('rejects a `reasoningFormat` from a different protocol instead of silently reinterpreting it', () => {
    expect(() => openAiAdapter({
      apiKey: 'key', api: 'chat-completions',
      // 'thinking-budget' is Anthropic's value; Chat Completions only knows
      // 'openai' | 'deepseek' | false.
      compat: { reasoningFormat: 'thinking-budget' as never },
    })).toThrow(/reasoningFormat/)
  })

})
