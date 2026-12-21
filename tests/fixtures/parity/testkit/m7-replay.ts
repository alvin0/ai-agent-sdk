import { fetchA2AEndpoint } from '../../../../packages/a2a/src/client/http-redirect.ts'
import { createGuardedMcpFetch } from '../../../../packages/mcp/src/client/http-security.ts'
import {
  assembleReport, ConformanceAssertionError, createCheckCollector, ProviderConformanceError,
} from '../../../../packages/testkit/src/provider/report.ts'

export async function recordM7Glue(): Promise<unknown> {
  const collector = createCheckCollector()
  collector.record('inert-construction')
  await collector.check('complete-usage', () => { throw new ConformanceAssertionError('total usage differs') })
  await collector.check('failure-redaction', () => { throw new Error('fixture-private') })
  const report = assembleReport(collector.checks)

  const start = 'https://one.invalid/tasks'
  const location = 'https://two.invalid/result'
  const requestTrace: unknown[] = []
  let cancelled = 0
  const fetch: typeof globalThis.fetch = async (input, init) => {
    const url = String(input)
    requestTrace.push([url, init?.method, new Headers(init?.headers).has('authorization'), init?.redirect])
    return url === start
      ? new Response(new ReadableStream({ cancel() { cancelled++ } }), { status: 303, headers: { location } })
      : new Response('result')
  }
  const response = await fetchA2AEndpoint(fetch, start, {
    method: 'POST', body: 'message', headers: { authorization: 'fixture' },
  }, {
    allowRedirects: true, signal: new AbortController().signal, teardownTimeoutMs: 100,
    validateEndpoint: input => new URL(input),
  })

  const chunks = [[1, 2], [3, 4]]
  let bodyCancel = ''
  const body = new ReadableStream<Uint8Array>({
    start(controller) { for (const chunk of chunks) controller.enqueue(Uint8Array.from(chunk)) },
    cancel(reason: Error) { bodyCancel = reason.message },
  })
  const limit = 3
  const guarded = createGuardedMcpFetch(async () => new Response(body), {
    requireHttps: true, allowPrivateNetwork: false, allowRedirects: false,
    maxTransportBytes: limit, timeoutMs: 5_000, teardownTimeoutMs: 100,
  })
  const bounded = await guarded('https://mcp.invalid/endpoint')
  if (bounded.body === null) throw new Error('MCP response lost its body')
  const reader = bounded.body.getReader()
  const first = await reader.read()
  const overflow = await reader.read().then(() => '', (error: Error) => error.message)
  return {
    testkit: { report, message: new ProviderConformanceError(report).message },
    a2a: { start, location, requestTrace, cancelled, body: await response.text() },
    mcp: { chunks, limit, first: Array.from(first.value ?? []), overflow, bodyCancel },
  }
}
