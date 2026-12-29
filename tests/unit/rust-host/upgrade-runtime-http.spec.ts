import { expect, it } from 'vitest'
import { resolveRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import type { HttpConnection, ProviderRequest, SseEvent } from '@alvin0/ai-agent-sdk-provider-http'
import { HttpModelAdapter } from '@alvin0/ai-agent-sdk-provider-http'

it('preserves the prepared endpoint and reads the request lazily across multiple sends', async () => {
  const trace: string[] = []
  const wires: unknown[] = []
  class Adapter extends HttpModelAdapter {
    protected readonly displayName = 'Packets'
    protected async connect(): Promise<HttpConnection> {
      trace.push('connect')
      return {
        baseUrl: 'https://invalid.example', headers: { 'x-test': 'original' }, streamIdleTimeoutMs: 1000,
        defaultMaxTokens: 11, models: [{ id: 'example', defaultMaxTokens: 7 }],
        retryPolicy: resolveRetryPolicy(undefined, 'test'),
        fetch: async (url, init) => {
          trace.push('send')
          wires.push([String(url), new Headers(init?.headers).get('x-test'), init?.body])
          const stream = 'data: a\n\ndata: b\n\ndata: stop\n\n'
          return new Response(stream, { headers: { 'content-type': 'text/event-stream' } })
        },
      }
    }
    protected endpointPath() { trace.push('path'); return '/send' }
    protected buildBody(request: ProviderRequest) {
      trace.push('body')
      return { model: request.model.id, tokens: request.maxTokens }
    }
    protected async *translate(events: AsyncIterable<SseEvent>) {
      for await (const event of events) {
        trace.push(event.data)
        if (event.data === 'stop') yield { type: 'finish', reason: { kind: 'stop' } } as const
      }
    }
  }
  const call = await new Adapter().prepareCall('packets', 'example')
  const input = Object.defineProperty({ provider: 'packets', model: 'example', messages: [] }, 'maxTokens', {
    get() { trace.push('tokens'); return undefined },
  })
  for (let i = 0; i < 2; i++) {
    const stream = call.stream(input)
    expect(trace.at(-1)).toBe(i === 0 ? 'connect' : 'finish')
    for await (const chunk of stream) trace.push(chunk.type)
  }
  const wire = ['https://invalid.example/send', 'original', '{"model":"example","tokens":7}']
  expect(wires).toEqual([wire, wire])
  expect(trace).toEqual(['connect', 'tokens', 'body', 'path', 'send', 'a', 'b', 'stop', 'finish',
    'tokens', 'path', 'send', 'a', 'b', 'stop', 'finish'])
})
