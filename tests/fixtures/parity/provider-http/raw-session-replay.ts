import type { resolveRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import type { withTransportSession } from '../../../../packages/provider-http/src/transport/session.ts'

export async function replayRawSession(transport: typeof withTransportSession, retry: typeof resolveRetryPolicy) {
  const encoded = '{"query":"hello"}'
  const response = '{"message":"fixture"}'
  const requests: { path: string; body: string }[] = []
  const sessions: { path: string; requestId: string | undefined; attemptId: string | undefined }[] = []
  const outcomes: unknown[] = []
  const stream = transport({
    provider: 'fixture', model: 'fixture-model', displayName: 'Fixture',
    path: '/raw', accept: 'application/json',
    body: { value: { query: 'hello' }, encoded, bytes: new TextEncoder().encode(encoded).length },
    context: {
      async startProviderAttempt() {
        return {
          attemptId: 'fixture-attempt',
          attemptNumber: 1,
          traceparent: '00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01',
          end({ status, dispatchState, reported, usageFinal }) {
            outcomes.push({ status, dispatchState, reported, usageFinal })
            return { status: 'missing', reported: undefined, attempts: 1 } as never
          },
        }
      },
    },
    connection: {
      baseUrl: 'https://fixture.invalid',
      headers: { 'content-type': 'application/json' },
      retryPolicy: retry({ mode: 'normal', maxRetries: 1 }, 'fixture'),
      async fetch(url, init) {
        requests.push({ path: new URL(String(url)).pathname, body: String(init?.body) })
        return new Response(response, {
          headers: { 'content-type': 'application/json', 'x-request-id': 'embedding-parity' },
        })
      },
    },
  }, async function* (session) {
    sessions.push({
      path: new URL(session.url).pathname,
      requestId: session.providerRequestId,
      attemptId: session.attemptId,
    })
    session.reportUsage({ inputTokens: 4 }, false)
    yield await session.response.text()
    session.reportOutcome('success')
  })
  const chunks = []
  for await (const chunk of stream) chunks.push(chunk)
  return { requests, sessions, chunks, outcomes }
}
