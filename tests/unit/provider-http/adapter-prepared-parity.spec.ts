import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { resolveRetryPolicy, type ModelInvocationContext } from '@alvin0/ai-agent-sdk-core'
import { HttpModelAdapter, type HttpConnection, type ProviderRequest, type SseEvent } from '../../../packages/provider-http/src/index.ts'

const fixture = new URL('../../fixtures/parity/provider-http/prepared-adapter.json', import.meta.url)

it('replays prepared adapter request shaping and body reuse', async () => {
  const trace: unknown[] = []
  const overrides = { mode: 'fixture' }
  const context = {
    declareProviderAttemptAccounting: () => trace.push('accounting'),
    get agentId() { trace.push('agentId'); return 'fixture-agent' },
    get providerOptions() { trace.push('providerOptions'); return { body: overrides } },
  } as ModelInvocationContext
  class Adapter extends HttpModelAdapter {
    protected readonly displayName = 'Prepared parity'
    protected async connect(provider: string): Promise<HttpConnection> {
      trace.push(['connect', provider])
      return {
        baseUrl: 'https://fixture.test', headers: {}, streamIdleTimeoutMs: 1000,
        defaultMaxTokens: 8, models: [{ id: 'exact', defaultMaxTokens: 5 }],
        retryPolicy: resolveRetryPolicy(undefined, 'fixture'),
        fetch: async (_url, init) => {
          trace.push(['send', init?.body])
          return new Response('data: complete\n\n', { headers: { 'content-type': 'text/event-stream' } })
        },
      }
    }
    protected endpointPath() { return '/generate' }
    protected buildBody(request: ProviderRequest) {
      trace.push(['body', Object.keys(request), request.providerOptionsBody === overrides])
      return { model: request.model.id, maxTokens: request.maxTokens, agentId: request.agentId, ...request.providerOptionsBody }
    }
    protected async *translate(events: AsyncIterable<SseEvent>) {
      for await (const _ of events) yield { type: 'finish', reason: { kind: 'stop' } } as const
    }
  }
  const call = await new Adapter().prepareCall('fixture', 'exact', undefined, context)
  const request = Object.defineProperty({ provider: 'fixture', model: 'exact', messages: [] }, 'maxTokens', {
    get() { trace.push('maxTokens'); return undefined },
  })
  for (const _ of [0, 1]) {
    for await (const chunk of call.stream(request)) trace.push(chunk.type)
  }
  expect(trace).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
