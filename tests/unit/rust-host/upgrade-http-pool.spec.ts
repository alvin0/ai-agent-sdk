import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { afterEach, expect, it } from 'vitest'
import { APP_IDENTITY, attributionHeaders, userAgent } from '@alvin0/ai-agent-sdk-core'
import { cleanupHttp2Fixtures, client, h2Server } from '../fixtures/node-http2.ts'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'pool.json')
const example = { product: 'demo', version: '2.4-rc', url: 'https://demo.invalid/a?x=1' }

afterEach(cleanupHttp2Fixtures)

function invalidTimeout() {
  try {
    client({ connectTimeoutMs: 0 })
    throw new Error('accepted zero timeout')
  } catch (error) {
    return (error as Error).message
  }
}

function identities() {
  expect(attributionHeaders()).not.toBe(attributionHeaders())
  return [undefined, example, { product: '', version: '1', url: '' }].map(identity => ({
    identity: identity ?? APP_IDENTITY,
    userAgent: userAgent(identity),
    headers: attributionHeaders(identity),
  }))
}

it('shares an HTTP/2 connection across a refusal and sends the caller’s attribution on each POST', async () => {
  const calls: unknown[] = []
  const peer = await h2Server((stream, headers, body) => {
    const path = headers[':path']
    const id = headers['x-test']
    calls.push({ method: headers[':method'], path, id, body, agent: headers['user-agent'] })
    stream.respond({ ':status': path === '/deny' ? 401 : 200, 'x-request-id': 'id-' + calls.length })
    stream.end('reply:' + body)
  })
  const fetch = client()
  const replies: unknown[] = []
  for (const path of ['/first', '/deny', '/last']) {
    const body = path.slice(1) + ' ☀'
    const headers = { 'x-test': path, ...attributionHeaders(example) }
    const response = await fetch(peer.origin + path, { method: 'POST', body, headers })
    replies.push({ status: response.status, id: response.headers.get('x-request-id'), text: await response.text() })
  }
  const report = { sessions: peer.sessions(), calls, replies, identities: identities(), refused: invalidTimeout() }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
