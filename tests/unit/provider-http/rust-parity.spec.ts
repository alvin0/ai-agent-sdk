import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { HttpModelAdapter, type HttpConnection, type ProviderRequestLogRecord, type ProviderResponseLogRecord, type SseEvent } from '../../../packages/provider-http/src/index.ts'
import { ModelError, resolveRetryPolicy, type ModelInvocationContext, type ProviderAttemptHandle } from '@alvin0/ai-agent-sdk-core'

const cases = [
  { name: 'success', status: 200, headers: { 'content-type': 'text/event-stream', 'x-request-id': 'fixture', 'set-cookie': 'fixture-cookie' }, body: 'event: message\ndata: hello\n\nevent: end\ndata: stop\n\n' },
  { name: 'rate limit', status: 429, headers: { 'content-type': 'application/json', 'retry-after': '2', 'x-request-id': 'fixture' }, body: '{"error":{"message":"try again","type":"throttled"}}' },
  { name: 'truncated stream', status: 200, headers: { 'content-type': 'text/event-stream' }, body: 'event: message\ndata: hello\n\n' },
]

function log(record: ProviderRequestLogRecord | ProviderResponseLogRecord) {
  const { id, timestamp, ...fields } = record
  return { ...fields, id: typeof id, timestamp: new Date(timestamp).toISOString() === timestamp }
}

async function run(
  entry: typeof cases[number],
  options: { stopAtFinish?: boolean; context?: ModelInvocationContext } = {},
) {
  const baseUrl = 'https://fixture.test'
  const requests: unknown[] = []
  const logs: unknown[] = []
  const chunks: unknown[] = []
  class FixtureAdapter extends HttpModelAdapter {
    protected readonly displayName = 'Fixture'
    protected async connect(): Promise<HttpConnection> {
      return {
        baseUrl, headers: { Authorization: 'Bearer fixture', 'X-Fixture': 'fixture' }, models: [], streamIdleTimeoutMs: 300_000, retryPolicy: resolveRetryPolicy(undefined, 'fixture'),
        fetch: async (url, init) => {
          requests.push({
            url, method: init?.method, redirect: init?.redirect,
            headers: Object.fromEntries(new Headers(init?.headers)), body: init?.body,
          })
          return new Response(entry.body, { status: entry.status, headers: entry.headers as Record<string, string> })
        },
      }
    }

    protected endpointPath() { return '/generate' }
    protected buildBody() { return { model: 'fixture', stream: true } }
    protected override observeRequest(record: ProviderRequestLogRecord) { logs.push(log(record)) }
    protected override observeResponse(record: ProviderResponseLogRecord) { logs.push(log(record)) }

    protected async *translate(events: AsyncIterable<SseEvent>) {
      for await (const event of events) {
        if (event.event === 'end') {
          yield { type: 'finish', reason: { kind: 'stop' } } as const
          return
        }
        yield { type: 'text-delta', index: 0, text: event.data } as const
      }
    }
  }
  let error: unknown = null
  try {
    const request = { provider: 'fixture', model: 'fixture', messages: [] }
    for await (const chunk of new FixtureAdapter().stream(request, options.context)) {
      chunks.push(chunk)
      if (options.stopAtFinish && chunk.type === 'finish') break
    }
  } catch (caught) {
    if (!(caught instanceof ModelError)) throw caught
    error = {
      name: caught.name, message: caught.message, code: caught.code, failure: caught.failure,
      cause: caught.cause instanceof Error ? { name: caught.cause.name, message: caught.cause.message } : caught.cause,
    }
  }
  return JSON.parse(JSON.stringify({ requests, logs, chunks, error })) as unknown
}

const fixtures = new URL('../../fixtures/parity/provider-http/generation.json', import.meta.url)

it('replays provider HTTP generation records captured from TypeScript', async () => {
  const records = []
  for (const input of cases) records.push({ input, output: await run(input) })
  expect(records).toEqual(JSON.parse(readFileSync(fixtures, 'utf8')))
})

it('settles a successful attempt when the consumer leaves on finish', async () => {
  const success = cases.find(entry => entry.name === 'success')
  if (success === undefined) throw new Error('missing success fixture')
  const end = vi.fn<ProviderAttemptHandle['end']>()
  await run(success, {
    stopAtFinish: true,
    context: { startProviderAttempt: async () => ({
      attemptId: 'fixture', attemptNumber: 1, traceparent: 'fixture', end,
    }) },
  })
  expect(end).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    dispatchState: 'sent', status: 'success',
  }))
})
